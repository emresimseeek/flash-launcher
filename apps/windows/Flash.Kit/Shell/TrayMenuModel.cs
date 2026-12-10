namespace Flash.Kit.Shell;

/// <summary>What a tray menu item does.</summary>
public enum TrayCommand
{
    /// <summary>A disabled text line or a separator.</summary>
    None,
    /// <summary>Show the panel.</summary>
    OpenFlash,
    /// <summary>Turn snippet expansion on or off.</summary>
    ExpandSnippets,
    /// <summary>Reopen the welcome window.</summary>
    Welcome,
    /// <summary>Open the settings window.</summary>
    Settings,
    /// <summary>Open the data folder that holds config.toml.</summary>
    OpenSettingsFolder,
    /// <summary>Open the log folder.</summary>
    OpenLogFolder,
    /// <summary>Quit Flash.</summary>
    Quit,
}

/// <summary>One menu row; a separator has no title. <paramref name="Checked"/> draws a check mark.</summary>
public sealed record TrayMenuItem(string? Title, TrayCommand Command, bool Enabled, bool Checked = false)
{
    /// <summary>Whether this row is a separator.</summary>
    public bool IsSeparator => Title is null;
}

/// <summary>The tray menu, in the Mac menu's order, built from the app's state.</summary>
public static class TrayMenuModel
{
    /// <summary>The items for the registered combo's display text (null when none is held), the status
    /// line (null when all is well), the known-holder note (null when none) and the snippet expand setting
    /// (null without a core, which hides its item).</summary>
    public static IReadOnlyList<TrayMenuItem> Items(string? registeredCombo, string? status, string? holderNote, bool? expandOn = null)
    {
        var items = new List<TrayMenuItem>
        {
            new(registeredCombo is null ? "Open Flash" : $"Open Flash ({registeredCombo})", TrayCommand.OpenFlash, true),
        };
        if (expandOn is { } on)
        {
            items.Add(new("Expand Snippets", TrayCommand.ExpandSnippets, true, on));
        }
        items.Add(new("Welcome to Flash…", TrayCommand.Welcome, true));
        items.Add(new("Settings…", TrayCommand.Settings, true));
        if (status is not null)
        {
            items.Add(new(status, TrayCommand.None, false));
        }
        if (holderNote is not null)
        {
            items.Add(new(holderNote, TrayCommand.None, false));
        }
        items.Add(new(null, TrayCommand.None, false));
        items.Add(new("Open Settings Folder", TrayCommand.OpenSettingsFolder, true));
        items.Add(new("Open Log Folder", TrayCommand.OpenLogFolder, true));
        items.Add(new("Quit Flash", TrayCommand.Quit, true));
        return items;
    }
}
