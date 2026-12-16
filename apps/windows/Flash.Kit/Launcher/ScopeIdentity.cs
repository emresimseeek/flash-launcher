using System.Text;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;
using Flash.Kit.Icons;

namespace Flash.Kit.Launcher;

/// <summary>Header placeholder and footer identity for an active non-root launcher scope.</summary>
/// <param name="Title">Short title shown in the bottom-left footer beside the scope badge.</param>
/// <param name="Placeholder">Search field placeholder tailored to the scope.</param>
/// <param name="SymbolName">System symbol name painted inside the footer badge.</param>
/// <param name="Tone">Badge colour family matching the scope's command icon.</param>
public sealed record ScopePresentation(string Title, string Placeholder, string SymbolName, BadgeTone Tone);

/// <summary>Maps any non-root <see cref="SearchScope"/> to its search placeholder and footer identity.</summary>
public static class ScopeIdentity
{
    /// <summary>Presentation metadata for <paramref name="scope"/>, using plugin title/id for plugin scopes.</summary>
    public static ScopePresentation For(SearchScope scope, string pluginTitle = "", string pluginId = "")
    {
        if (scope is SearchScope.Plugin or SearchScope.PluginPage)
        {
            var name = pluginTitle.Length > 0 ? pluginTitle : pluginId.Length > 0 ? pluginId : "Plugin";
            return new ScopePresentation(name, $"Search {name}\u2026", "AllApps", BadgeTone.Magenta);
        }
        return scope switch
        {
            SearchScope.Clipboard => new(ClipboardScope.Header, ClipboardScope.Placeholder, RowGlyphs.For(RecordKinds.Clip, "") ?? "Document", BadgeTone.Indigo),
            SearchScope.Files => new("Search Files", "Search files\u2026", "Folder", BadgeTone.Azure),
            SearchScope.Downloads => new("Downloads", "Search downloads\u2026", "Download", BadgeTone.Azure),
            SearchScope.RecentFiles => new("Recent Files", "Search recent files\u2026", "Clock", BadgeTone.Azure),
            SearchScope.FolderBrowse => new("Browse Files", "Filter folder\u2026", "Folder", BadgeTone.Azure),
            SearchScope.LargeFiles => new("Large Files", "Search large files\u2026", "Document", BadgeTone.Azure),
            SearchScope.FileSelection => new("File Actions", "Search file actions\u2026", "Folder", BadgeTone.Azure),
            SearchScope.Snippets => new("Snippets", "Search snippets\u2026", "Font", BadgeTone.Emerald),
            SearchScope.Quicklinks => new("Quicklinks", "Search quicklinks\u2026", "Link", BadgeTone.Sky),
            SearchScope.Store or SearchScope.StoreSource or SearchScope.StorePublish => new("Plugin Store", "Search plugins\u2026", "Shop", BadgeTone.Magenta),
            SearchScope.Emoji => new("Emoji & Symbols", "Search emoji\u2026", "Emoji2", BadgeTone.Gold),
            SearchScope.Calculator => new("Calculator History", "Search calculations\u2026", "Calculator", BadgeTone.Amber),
            SearchScope.Calendar => new("My Schedule", "Search events\u2026", "Calendar", BadgeTone.Coral),
            SearchScope.Screenshots => new("Screenshots", "Search screenshots\u2026", "Camera", BadgeTone.Coral),
            SearchScope.FlashNotes or SearchScope.AppNotes or SearchScope.AppNoteCreate => new("Notes", "Search notes\u2026", "Memo", BadgeTone.Amber),
            SearchScope.FlashTasks or SearchScope.Reminders or SearchScope.ReminderAdd => new("Tasks", "Search tasks\u2026", "Accept", BadgeTone.Gold),
            SearchScope.Processes or SearchScope.Monitor => new("System Monitor", "Search processes\u2026", "View", BadgeTone.Slate),
            SearchScope.OpenWindows => new("Switch Windows", "Search open windows\u2026", "SwitchApps", BadgeTone.Violet),
            SearchScope.MenuItems => new("Menu Items", "Search menu items\u2026", "List", BadgeTone.Violet),
            SearchScope.Timers => new("Timers", "Search timers\u2026", "Clock", BadgeTone.Rose),
            SearchScope.Translate => new("Translate", "Type text to translate\u2026", "Globe", BadgeTone.Sky),
            SearchScope.Define => new("Dictionary", "Type a word to define\u2026", "Library", BadgeTone.Sky),
            SearchScope.NowPlaying => new("Media Controller", "Search media\u2026", "Play", BadgeTone.Rose),
            SearchScope.AudioOutput => new("Audio Output", "Search output devices\u2026", "Volume", BadgeTone.Rose),
            SearchScope.AudioInput => new("Audio Input", "Search input devices\u2026", "Microphone", BadgeTone.Rose),
            SearchScope.BrowserHistory or SearchScope.Bookmarks or SearchScope.BrowserTabs or SearchScope.WebHistory or SearchScope.FrontTab => new("Browser", "Search browser\u2026", "Globe", BadgeTone.Sky),
            SearchScope.Projects or SearchScope.GitRepos => new("Projects", "Search projects\u2026", "Folder", BadgeTone.Azure),
            SearchScope.Obsidian => new("Obsidian", "Search notes\u2026", "Document", BadgeTone.Violet),
            SearchScope.Packages => new("Packages", "Search packages\u2026", "Download", BadgeTone.Amber),
            SearchScope.OnePassword or SearchScope.Bitwarden or SearchScope.Otp => new("Passwords", "Search vault\u2026", "Permissions", BadgeTone.Indigo),
            SearchScope.Bluetooth => new("Bluetooth", "Search devices\u2026", "Audio", BadgeTone.Sky),
            SearchScope.Wifi or SearchScope.IpAddresses or SearchScope.SpeedTest => new("Network", "Search network\u2026", "Globe", BadgeTone.Sky),
            SearchScope.Contacts => new("Contacts", "Search contacts\u2026", "Contact", BadgeTone.Azure),
            SearchScope.Output => new("Command Output", "Filter output\u2026", "Repair", BadgeTone.Teal),
            SearchScope.Text => new("Text Actions", "Search text actions\u2026", "Edit", BadgeTone.Teal),
            _ => Fallback(scope),
        };
    }

    private static ScopePresentation Fallback(SearchScope scope)
    {
        var title = Humanize(scope.ToString());
        return new ScopePresentation(title, $"Search {title.ToLowerInvariant()}\u2026", "Go", BadgeTone.Violet);
    }

    private static string Humanize(string pascal)
    {
        if (pascal.Length == 0)
        {
            return "Scope";
        }
        var sb = new StringBuilder(pascal.Length + 4);
        for (var i = 0; i < pascal.Length; i++)
        {
            var c = pascal[i];
            if (i > 0 && char.IsUpper(c) && char.IsLower(pascal[i - 1]))
            {
                sb.Append(' ');
            }
            sb.Append(c);
        }
        return sb.ToString();
    }
}
