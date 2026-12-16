using Flash.Core;
using Flash.Kit.Clipboard;
using Flash.Kit.Icons;

namespace Flash.Kit.Launcher;

/// <summary>Centered empty-state presentation for a built-in launcher scope.</summary>
/// <param name="Title">Primary heading shown in the empty state.</param>
/// <param name="Subtitle">Helpful 1-2 line guidance shown beneath the heading.</param>
/// <param name="SymbolName">System symbol name painted inside the empty-state badge.</param>
/// <param name="Tone">Badge colour family matching the scope identity.</param>
/// <param name="ActionLabel">Optional primary action button label (e.g. "Open Snippets Settings").</param>
/// <param name="SettingsPage">Optional Settings page id opened by the action button.</param>
public sealed record ScopeEmptyContent(
    string Title,
    string Subtitle,
    string SymbolName,
    BadgeTone Tone,
    string? ActionLabel = null,
    string? SettingsPage = null);

/// <summary>Maps every built-in <see cref="SearchScope"/> to accurate, helpful empty-state copy.</summary>
public static class ScopeEmptyStates
{
    /// <summary>Builds the empty-state presentation for <paramref name="scope"/>.</summary>
    public static ScopeEmptyContent For(
        SearchScope scope,
        string? clipboardOffLine = null,
        string query = "",
        string pluginTitle = "",
        string pluginId = "")
    {
        var hasQuery = !string.IsNullOrWhiteSpace(query);
        var identity = ScopeIdentity.For(scope, pluginTitle, pluginId);

        if (scope == SearchScope.Clipboard)
        {
            if (!string.IsNullOrWhiteSpace(clipboardOffLine))
            {
                return new ScopeEmptyContent(
                    "Clipboard history is off",
                    clipboardOffLine,
                    identity.SymbolName,
                    identity.Tone,
                    "Open Clipboard Settings",
                    "clipboard");
            }
            return hasQuery
                ? new ScopeEmptyContent(
                    "No matching clips",
                    "Try a different search term or type filter.",
                    identity.SymbolName,
                    identity.Tone)
                : new ScopeEmptyContent(
                    ClipboardScope.EmptyLine,
                    "Copy text, links, or images and they will appear here.",
                    identity.SymbolName,
                    identity.Tone);
        }

        return scope switch
        {
            SearchScope.Snippets => hasQuery
                ? new ScopeEmptyContent("No matching snippets", "Try a different title, keyword, or text.", identity.SymbolName, identity.Tone)
                : new ScopeEmptyContent(
                    "No snippets yet",
                    "Create reusable text templates in Settings \u2192 Snippets.",
                    identity.SymbolName,
                    identity.Tone,
                    "Open Snippets Settings",
                    "snippets"),
            SearchScope.Quicklinks => hasQuery
                ? new ScopeEmptyContent("No matching quicklinks", "Try a different name, alias, or web address.", identity.SymbolName, identity.Tone)
                : new ScopeEmptyContent(
                    "No quicklinks yet",
                    "Add frequently opened URLs or folders in Settings \u2192 Quicklinks.",
                    identity.SymbolName,
                    identity.Tone,
                    "Open Quicklinks Settings",
                    "quicklinks"),
            SearchScope.Files or SearchScope.Downloads or SearchScope.RecentFiles or SearchScope.FolderBrowse or SearchScope.LargeFiles =>
                new ScopeEmptyContent(
                    "No matching files",
                    "Try a filename, extension, or folder name.",
                    identity.SymbolName,
                    identity.Tone),
            SearchScope.Calculator => hasQuery
                ? new ScopeEmptyContent("No matching calculations", "Try a different expression or value.", identity.SymbolName, identity.Tone)
                : new ScopeEmptyContent(
                    "No calculator history yet",
                    "Type a math expression or currency conversion in root search.",
                    identity.SymbolName,
                    identity.Tone),
            SearchScope.Emoji => new ScopeEmptyContent(
                "No matching emoji",
                "Try a different keyword or category.",
                identity.SymbolName,
                identity.Tone),
            SearchScope.Calendar => new ScopeEmptyContent(
                "No upcoming events",
                "Connect a calendar account in Settings \u2192 Calendar.",
                identity.SymbolName,
                identity.Tone,
                "Open Calendar Settings",
                "calendar"),
            SearchScope.FlashNotes or SearchScope.AppNotes => hasQuery
                ? new ScopeEmptyContent("No matching notes", "Try a different title or keyword.", identity.SymbolName, identity.Tone)
                : new ScopeEmptyContent(
                    "No notes yet",
                    "Create a note to keep ideas, checklists, and snippets close.",
                    identity.SymbolName,
                    identity.Tone),
            SearchScope.FlashTasks or SearchScope.Reminders => hasQuery
                ? new ScopeEmptyContent("No matching tasks", "Try a different task title.", identity.SymbolName, identity.Tone)
                : new ScopeEmptyContent(
                    "No tasks yet",
                    "Add a task to keep track of what needs to get done.",
                    identity.SymbolName,
                    identity.Tone),
            SearchScope.Screenshots => new ScopeEmptyContent(
                "No screenshots yet",
                "Capture an area or window and it will appear here.",
                identity.SymbolName,
                identity.Tone),
            SearchScope.Timers => new ScopeEmptyContent(
                "No active timers",
                "Type a duration like 10m to start a countdown.",
                identity.SymbolName,
                identity.Tone),
            SearchScope.BrowserHistory or SearchScope.Bookmarks or SearchScope.BrowserTabs or SearchScope.WebHistory =>
                new ScopeEmptyContent(
                    "No matching browser items",
                    "Try a page title or website address.",
                    identity.SymbolName,
                    identity.Tone),
            _ => hasQuery
                ? new ScopeEmptyContent(
                    $"No matching {identity.Title.ToLowerInvariant()}",
                    "Try a different search query.",
                    identity.SymbolName,
                    identity.Tone)
                : new ScopeEmptyContent(
                    $"No {identity.Title.ToLowerInvariant()} yet",
                    "Nothing to show here right now.",
                    identity.SymbolName,
                    identity.Tone),
        };
    }

    /// <summary>Single-line summary matching <see cref="For"/> for accessibility and status fallbacks.</summary>
    public static string Line(SearchScope scope, string? clipboardOffLine = null, string query = "", string pluginTitle = "", string pluginId = "") =>
        For(scope, clipboardOffLine, query, pluginTitle, pluginId).Title;
}
