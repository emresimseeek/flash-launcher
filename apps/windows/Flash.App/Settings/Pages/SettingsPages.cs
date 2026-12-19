using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Settings.Pages;

/// <summary>The one place the settings pages are registered, each in its sidebar group, in sidebar order. A later page is one more
/// registration here; the window and the settings model never name a page.</summary>
internal static class SettingsPages
{
    /// <summary>The registry with Flash's own pages.</summary>
    public static SettingsPageRegistry Create(
        SettingsServices services,
        Func<ShortcutRecorder> recorder,
        Func<string, string?> appName,
        Func<Task<string?>> pickFolder,
        Action<Uri>? openUrl = null,
        Action<string>? copyTransient = null,
        Func<Task<string?>>? pickFile = null)
    {
        var registry = new SettingsPageRegistry();
        registry.Register(new(SettingsTarget.GeneralPage, "General", "Setting", core => new GeneralPageModel(core, services), new[] { "commands", "ui", "home", "launcher" },
            (host, model) => new GeneralPage(host, (GeneralPageModel)model, recorder()))
        {
            Group = SettingsGroups.General,
            Description = "Hotkey, startup, updates and launcher behavior.",
            Keywords = new[] { "hotkey", "shortcut", "login", "startup", "updates", "nightly", "stable", "escape", "suggestions", "pins", "game mode", "quick look", "history" },
            AvailableWithoutCore = true,
        });
        registry.Register(new(SettingsTarget.AppearancePage, "Appearance", "View", core => new AppearancePageModel(core, services), AppearancePageModel.Sections,
            (host, model) => new AppearancePage(host, (AppearancePageModel)model))
        {
            Group = SettingsGroups.General,
            Description = "Theme, accent colour, sizing and launcher chrome.",
            Keywords = new[] { "theme", "dark", "light", "accent", "color", "window size", "compact", "density", "emoji", "skin tone" },
        });
        registry.Register(new(SettingsTarget.DesktopShellPage, "Desktop Shell", "SwitchApps", core => new DesktopShellPageModel(core, services), DesktopShellPageModel.Sections,
            (host, model) => new DesktopShellPage(host, (DesktopShellPageModel)model))
        {
            Group = SettingsGroups.General,
            Description = "Flash Dock, Top Bar, Flash Island and taskbar integration.",
            Keywords = new[] { "dock", "top bar", "island", "taskbar", "magnification", "genie", "recycle bin", "weather", "clock", "battery" },
        });
        registry.Register(new("commands", "Commands", "Keyboard", core => new CommandsPageModel(core, services), new[] { "commands" },
            (host, model) => new CommandsPage(host, (CommandsPageModel)model, recorder()))
        {
            // The page scrolls its own virtualized list, so its search bar stays put above the rows.
            IsSelfScrolling = true,
            Group = SettingsGroups.General,
            Description = "Aliases, hotkeys and search visibility for every command.",
            Keywords = new[] { "alias", "hotkey", "shortcut", "apps", "applications", "disable", "hide" },
        });
        registry.Register(new(SettingsTarget.ThemeStudioPage, "Theme Studio", "Edit", core => new ThemeStudioPageModel(core, services), ThemeStudioPageModel.Sections,
            (host, model) => new ThemeStudioPage(host, (ThemeStudioPageModel)model))
        {
            Group = SettingsGroups.General,
            Description = "Themes, accent colours and your own palettes.",
            Keywords = new[] { "glass", "opacity", "blur", "acrylic", "mica", "palette", "custom theme" },
        });
        registry.Register(new(SettingsTarget.WidgetsPage, "Widgets", "ViewAll", core => new WidgetsPageModel(core, services), WidgetsPageModel.Sections,
            (host, model) => new WidgetsPage(host, (WidgetsPageModel)model))
        {
            Group = SettingsGroups.General,
            Description = "Live cards above the empty Root Search.",
            Keywords = new[] { "bento", "strip", "cards", "weather", "system monitor", "now playing", "focus timer" },
        });
        registry.Register(new("ai", "AI", "Comment",
            core => new AiPageModel(core, services, new Flash.App.Platform.UiTimers(Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread())), AiPageModel.Sections,
            (host, model) => new AiPage(host, (AiPageModel)model, recorder(), services.OpenMcpHub))
        {
            Group = SettingsGroups.Intelligence,
            Description = "Providers, models and chat defaults.",
            Keywords = new[] { "providers", "models", "chat", "quick ai", "ollama", "claude", "codex", "openai", "anthropic", "gemini", "presets", "temperature", "reasoning", "api key" },
        });
        registry.Register(new("mcp", "MCP Hub", "AllApps", core => new McpPageModel(core, services), McpPageModel.Sections,
            (host, model) => new McpPage(host, (McpPageModel)model, services.OpenMcpHub))
        {
            Group = SettingsGroups.Intelligence,
            Description = "The MCP servers Flash hosts and connects to.",
            Keywords = new[] { "servers", "tools", "model context protocol" },
        });
        registry.Register(new("dictation", "Dictation", "Microphone", core => new DictationPageModel(core, services), DictationPageModel.Sections,
            (host, model) => new DictationPage(host, (DictationPageModel)model))
        {
            Group = SettingsGroups.Intelligence,
            Description = "Voice typing: its hotkey, engine and language.",
            Keywords = new[] { "voice", "microphone", "whisper", "speech", "language" },
        });
        registry.Register(new("clipboard", "Clipboard", "Paste", core => new ClipboardPageModel(core, services), ClipboardPageModel.Sections,
            (host, model) => new ClipboardPage(host, (ClipboardPageModel)model, appName))
        {
            Group = SettingsGroups.Productivity,
            Description = "History, how long it is kept and what is skipped.",
            Keywords = new[] { "history", "retention", "encrypt", "ignored apps", "auto-tags", "password" },
        });
        registry.Register(new("snippets", "Snippets", "Font", core => new SnippetsPageModel(core, services), new[] { "snippets" },
            (host, model) => new SnippetsPage(host, (SnippetsPageModel)model))
        {
            Group = SettingsGroups.Productivity,
            Description = "Text that expands from a keyword.",
            Keywords = new[] { "expand", "keyword", "templates", "text" },
        });
        registry.Register(new("quicklinks", "Quicklinks", "Link", core => new QuicklinksPageModel(core), new[] { "quicklinks" },
            (host, model) => new QuicklinksPage(host, (QuicklinksPageModel)model))
        {
            Group = SettingsGroups.Productivity,
            Description = "Saved links and searches with a placeholder.",
            Keywords = new[] { "links", "bookmarks", "search", "favicon", "web" },
        });
        registry.Register(new("files", "Files", "Folder", core => new FilesPageModel(core, services), new[] { "files" },
            (_, model) => new FilesPage((FilesPageModel)model, pickFolder))
        {
            Group = SettingsGroups.Productivity,
            Description = "The folders file search reads, and what it skips.",
            Keywords = new[] { "folders", "index", "search", "exclude", "skip" },
        });
        registry.Register(new("calendar", "Calendar", "Calendar", core => new CalendarPageModel(core, services.OpenCalendarWindow, openUrl), CalendarPageModel.Sections,
            (host, model) => new CalendarPage(host, (CalendarPageModel)model))
        {
            Group = SettingsGroups.Productivity,
            Description = "Google and iCloud calendars, Up Next and the Calendar window.",
            Keywords = new[] { "google", "icloud", "up next", "meetings", "schedule" },
        });
        registry.Register(new("plugins", "Plugins", "AllApps",
            core => new PluginsPageModel(core, openUrl, copyTransient, services.PluginSecrets, services), new[] { "plugins", "commands", "core" },
            (host, model) => new PluginsPage(host, (PluginsPageModel)model, recorder(), pickFolder, services.Media, services.OpenPluginStore))
        {
            IsSelfScrolling = true,
            Group = SettingsGroups.Ecosystem,
            Description = "Installed plugins, their settings and their commands.",
            Keywords = new[] { "extensions", "store", "media controller", "tray player", "lyrics", "developer" },
        });
        registry.Register(new(SettingsTarget.AdvancedPage, "Advanced", "Repair", core => new AdvancedPageModel(core, services),
            new[] { "core", "calculator", "hyperkey", "auto_quit", "paste", "windows", "notes", "sync_e2ee" },
            (host, model) => new AdvancedPage(host, (AdvancedPageModel)model, pickFolder, pickFile))
        {
            Group = SettingsGroups.System,
            Description = "Backup, sync, migration and the finer switches.",
            Keywords = new[] { "backup", "sync", "e2ee", "migrate", "import", "hyper key", "caps lock", "auto-quit", "paste", "window management", "screen gap", "notes", "web panel", "developer mode", "logs", "config" },
        });
        // Last, so an unknown stored page still falls back to General; the account card opens it, not a sidebar line.
        registry.Register(new(AccountPage.Id, "Flash Account", "Contact", core => new AccountPageModel(core, openUrl, copyTransient), AccountPageModel.Sections,
            (host, model) => new AccountPage(host, (AccountPageModel)model))
        {
            Group = SettingsGroups.System,
            Description = "Your account, its sign-in and what syncs.",
            HoldsAccount = true,
            InSidebar = false,
        });
        registry.Check(name => SymbolOf(name) is not null);
        return registry;
    }

    /// <summary>The Symbol a registry name stands for.</summary>
    public static Symbol? SymbolOf(string name) => SymbolNames.Of(name);
}
