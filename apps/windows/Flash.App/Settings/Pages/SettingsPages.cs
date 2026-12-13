using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Settings.Pages;

/// <summary>The one place the settings pages are registered, in sidebar order. A later page is one more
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
        registry.Register(new("general", "General", "Setting", core => new GeneralPageModel(core, services), new[] { "commands", "ui", "home", "emoji", "launcher" },
            (host, model) => new GeneralPage(host, (GeneralPageModel)model, recorder())));
        registry.Register(new("commands", "Commands", "Keyboard", core => new CommandsPageModel(core, services), new[] { "commands" },
            (host, model) => new CommandsPage(host, (CommandsPageModel)model, recorder())));
        registry.Register(new("quicklinks", "Quicklinks", "Link", core => new QuicklinksPageModel(core), new[] { "quicklinks" },
            (host, model) => new QuicklinksPage(host, (QuicklinksPageModel)model)));
        registry.Register(new("clipboard", "Clipboard", "Paste", core => new ClipboardPageModel(core, services), ClipboardPageModel.Sections,
            (host, model) => new ClipboardPage(host, (ClipboardPageModel)model, appName)));
        registry.Register(new("snippets", "Snippets", "Font", core => new SnippetsPageModel(core, services), new[] { "snippets" },
            (host, model) => new SnippetsPage(host, (SnippetsPageModel)model)));
        registry.Register(new("files", "Files", "Folder", core => new FilesPageModel(core, services), new[] { "files" },
            (_, model) => new FilesPage((FilesPageModel)model, pickFolder)));
        registry.Register(new("plugins", "Plugins", "AllApps",
            core => new PluginsPageModel(core, openUrl, copyTransient, services.PluginSecrets, services), new[] { "plugins", "commands", "core" },
            (host, model) => new PluginsPage(host, (PluginsPageModel)model, recorder(), pickFolder, services.Media))
        {
            IsSelfScrolling = true,
        });
        registry.Register(new(SettingsTarget.WidgetsPage, "Widgets", "ViewAll", core => new WidgetsPageModel(core, services), WidgetsPageModel.Sections,
            (host, model) => new WidgetsPage(host, (WidgetsPageModel)model)));
        registry.Register(new("dictation", "Dictation", "Microphone", core => new DictationPageModel(core, services), DictationPageModel.Sections,
            (host, model) => new DictationPage(host, (DictationPageModel)model)));
        registry.Register(new("ai", "AI", "Comment", core => new AiPageModel(core), AiPageModel.Sections,
            (host, model) => new AiPage(host, (AiPageModel)model)));
        registry.Register(new("mcp", "MCP Hub", "AllApps", core => new McpPageModel(core, services), McpPageModel.Sections,
            (host, model) => new McpPage(host, (McpPageModel)model, services.OpenMcpHub)));
        registry.Register(new(SettingsTarget.BrowserExtensionPage, "Browser Extension", "Globe", core => new BrowserExtensionPageModel(core, services), BrowserExtensionPageModel.Sections,
            (host, model) => new BrowserExtensionPage(host, (BrowserExtensionPageModel)model)));
        registry.Register(new(SettingsTarget.ThemeStudioPage, "Theme Studio", "Edit", core => new ThemeStudioPageModel(core, services), ThemeStudioPageModel.Sections,
            (host, model) => new ThemeStudioPage(host, (ThemeStudioPageModel)model)));
        registry.Register(new(SettingsTarget.AdvancedPage, "Advanced", "Repair", core => new AdvancedPageModel(core, services),
            new[] { "core", "calculator", "hyperkey", "auto_quit", "paste", "windows", "notes", "sync_e2ee" },
            (host, model) => new AdvancedPage(host, (AdvancedPageModel)model, pickFolder, pickFile)));
        registry.Check(name => SymbolOf(name) is not null);
        return registry;
    }

    /// <summary>The Symbol a registry name stands for.</summary>
    public static Symbol? SymbolOf(string name) => SymbolNames.Of(name);
}
