namespace Flash.Kit.Settings;

/// <summary>What the settings window opens at for an item.</summary>
public enum SettingsFocus
{
    /// <summary>The item's alias editor.</summary>
    Alias,
    /// <summary>The item's shortcut recorder, recording.</summary>
    Hotkey,
    /// <summary>The quicklink's editor.</summary>
    Quicklink,
    /// <summary>The plugin's settings card.</summary>
    Plugin,
}

/// <summary>A page and an item on it, for a row action that edits the item in settings.</summary>
/// <param name="PageId">The page's registry id.</param>
/// <param name="ItemKey">The row's item key.</param>
/// <param name="Focus">What opens for the item.</param>
public sealed record SettingsTarget(string PageId, string ItemKey, SettingsFocus Focus)
{
    /// <summary>A new quicklink's name and address the editor opens with, or null.</summary>
    public QuicklinkDraft? Draft { get; init; }

    /// <summary>The general settings page.</summary>
    public const string GeneralPage = "general";

    /// <summary>The appearance settings page (theme, accent, window sizing and chrome).</summary>
    public const string AppearancePage = "appearance";

    /// <summary>The desktop shell settings page (Flash Dock, Top Bar, Flash Island and taskbar recovery).</summary>
    public const string DesktopShellPage = "desktop_shell";

    /// <summary>The page for aliases and shortcuts.</summary>
    public const string CommandsPage = "commands";

    /// <summary>The quicklinks page.</summary>
    public const string QuicklinksPage = "quicklinks";

    /// <summary>The plugins page.</summary>
    public const string PluginsPage = "plugins";

    /// <summary>The MCP Hub settings page.</summary>
    public const string McpPage = "mcp";

    /// <summary>The dedicated Root Search Widgets settings page.</summary>
    public const string WidgetsPage = "widgets";

    /// <summary>The Theme Studio settings page.</summary>
    public const string ThemeStudioPage = "theme_studio";

    /// <summary>The Advanced settings page (includes Migrator and Cloud Sync E2EE).</summary>
    public const string AdvancedPage = "advanced";

    /// <summary>The prefix of a quicklink's item key.</summary>
    public const string QuicklinkKeyPrefix = "quicklinks:";

    /// <summary>The quicklink id inside a quicklink's item key, or null for any other key.</summary>
    public long? QuicklinkId =>
        ItemKey.StartsWith(QuicklinkKeyPrefix, StringComparison.Ordinal)
        && long.TryParse(ItemKey.AsSpan(QuicklinkKeyPrefix.Length), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var id)
            ? id
            : null;
}

/// <summary>A quicklink not saved yet, as the editor opens filled in with it.</summary>
/// <param name="Name">The name field.</param>
/// <param name="Url">The URL field.</param>
/// <param name="OpensInFlash">Whether it opens in Flash's web panel: a page saved from the panel does.</param>
public sealed record QuicklinkDraft(string Name, string Url, bool OpensInFlash = false);

/// <summary>A page model that can open at an item, so the window needs no page type to send it there.</summary>
public interface ISettingsTargetPage
{
    /// <summary>Opens the page at the target's item; the page opens its editor when it is built.</summary>
    void Focus(SettingsTarget target);
}
