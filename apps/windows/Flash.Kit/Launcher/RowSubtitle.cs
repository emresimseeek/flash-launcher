using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;

namespace Flash.Kit.Launcher;

/// <summary>
/// Inline row subtitle formatting and title-width budgeting. Keeps File Search parent folders,
/// Quicklink hosts, and command context crisp while guaranteeing the right-hand kind label stays visible.
/// </summary>
public static class RowSubtitle
{
    // Non-text columns inside a row (leading inset, icon, icon-to-title gap, trailing inset).
    private static readonly double _baseNonTextChrome =
        LauncherLayout.RowIconLeft
        + FlashTokens.Launcher.RowIconSize
        + LauncherLayout.RowIconToTitle
        + LauncherLayout.RowKindRight;

    // Additional room reserved when the right-hand kind label is shown.
    private static readonly double _kindLabelChrome =
        FlashTokens.Space.M
        + (FlashTokens.Launcher.RowIconSize * 4);

    /// <summary>
    /// The single-line subtitle to draw beside <paramref name="record"/>'s title, or empty when none applies.
    /// In narrow split-pane lists (<paramref name="suppressForNarrowList"/>), subtitles are omitted so titles breathe.
    /// </summary>
    public static string Display(ResultRecord record, bool suppressForNarrowList = false, string? userHome = null)
    {
        ArgumentNullException.ThrowIfNull(record);
        if (suppressForNarrowList)
        {
            return "";
        }
        var raw = FirstLine(record.Subtitle);
        if (raw.Length > 0)
        {
            return FormatRaw(record, raw, userHome);
        }
        if (record.Kind is RecordKinds.File or RecordKinds.Folder && record.IconKey.Length > 0)
        {
            return ParentFolder(record.IconKey, userHome);
        }
        if (record.Kind == RecordKinds.Command)
        {
            return CommandContext(record.IconKey, record.Title);
        }
        if (record.Kind == RecordKinds.SettingsPane)
        {
            return ContainsWord(record.Title, "System") ? "" : "System";
        }
        return "";
    }

    /// <summary>
    /// Maximum width the row title may take so subtitles and kind labels stay readable without clipping off-edge.
    /// </summary>
    public static double TitleMaxWidth(double rowWidth, bool hasSubtitle, bool hasKindLabel = true)
    {
        var effectiveWidth = rowWidth > 0 ? rowWidth : FlashTokens.Launcher.Width;
        var chrome = _baseNonTextChrome + (hasKindLabel ? _kindLabelChrome : 0);
        var textRoom = Math.Max(effectiveWidth - chrome, FlashTokens.Launcher.ArgumentFieldWidth);
        return hasSubtitle ? Math.Floor(textRoom * FlashTokens.Launcher.TitleMaxFraction) : Math.Floor(textRoom);
    }

    private static string FormatRaw(ResultRecord record, string raw, string? userHome)
    {
        if (string.Equals(raw, record.Title, StringComparison.OrdinalIgnoreCase))
        {
            return "";
        }
        if (record.Kind is RecordKinds.File or RecordKinds.Folder)
        {
            return AbbreviateHome(raw, userHome);
        }
        if (record.Kind == RecordKinds.Quicklink && Uri.TryCreate(raw, UriKind.Absolute, out var uri) && uri.Host.Length > 0)
        {
            return uri.Host.StartsWith("www.", StringComparison.OrdinalIgnoreCase) ? uri.Host[4..] : uri.Host;
        }
        return raw;
    }

    private static string ParentFolder(string fullPath, string? userHome)
    {
        var dir = Path.GetDirectoryName(fullPath.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar));
        return string.IsNullOrEmpty(dir) ? "" : AbbreviateHome(dir, userHome);
    }

    private static string AbbreviateHome(string path, string? userHome)
    {
        if (!string.IsNullOrEmpty(userHome))
        {
            var trimmedHome = userHome.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            if (path.Equals(trimmedHome, StringComparison.OrdinalIgnoreCase))
            {
                return "~";
            }
            if (path.StartsWith(trimmedHome + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
            {
                return "~" + path[trimmedHome.Length..];
            }
        }
        return path;
    }

    private static string CommandContext(string iconKey, string title)
    {
        if (iconKey.Length == 0)
        {
            return "";
        }
        var dot = iconKey.IndexOf('.', StringComparison.Ordinal);
        var prefix = dot > 0 ? iconKey[..dot] : iconKey;
        var label = prefix switch
        {
            "ai" => "Flash AI",
            "clipboard" => "Clipboard",
            "calendar" => "Calendar",
            "capture" or "screenshots" => "Screen Capture",
            "files" or "projects" => "Files",
            "notes" => "Notes",
            "tasks" => "Tasks",
            "snippets" => "Snippets",
            "quicklinks" => "Quicklinks",
            "store" or "plugins" => "Store",
            "media" or "audio" => "Media",
            "dictation" => "Dictation",
            "mcp" => "MCP",
            "dev" or "shell" => "Developer",
            "network" or "net" or "wifi" or "bluetooth" => "Network",
            "browsers" or "browser" or "web" => "Browser",
            "windows" or "workspaces" or "navigation" => "Windows",
            "timers" => "Timers",
            "emoji" => "Emoji",
            "calculator" => "Calculator",
            "system" => "System",
            "flash" => "Flash",
            _ => "",
        };
        if (label.Length == 0 || ContainsWord(title, label))
        {
            return "";
        }
        return label;
    }

    private static bool ContainsWord(string title, string label) =>
        title.Contains(label, StringComparison.OrdinalIgnoreCase);

    private static string FirstLine(string value)
    {
        var span = value.AsSpan().Trim();
        var end = span.IndexOfAny('\r', '\n');
        return (end < 0 ? span : span[..end]).TrimEnd().ToString();
    }
}
