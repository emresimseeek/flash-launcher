namespace Flash.Kit.DesktopShell;

/// <summary>What a click on a slot does.</summary>
public enum DockClickKind
{
    /// <summary>Nothing (the divider).</summary>
    None,

    /// <summary>Start the app.</summary>
    Launch,

    /// <summary>Bring the window forward (restoring it when minimized).</summary>
    Focus,

    /// <summary>Minimize the window that is already in front.</summary>
    Minimize,

    /// <summary>Show the window preview to pick one.</summary>
    Preview,

    /// <summary>Open the folder stack's list.</summary>
    OpenStack,

    /// <summary>Open the Recycle Bin.</summary>
    OpenRecycleBin,
}

/// <summary>A click's outcome and the window it acts on (0 when none).</summary>
public readonly record struct DockClick(DockClickKind Kind, nint Window = 0);

/// <summary>An entry of a slot's right-click menu.</summary>
public enum DockMenuCommand
{
    /// <summary>Pin the running app.</summary>
    Pin,

    /// <summary>Unpin the app.</summary>
    Unpin,

    /// <summary>Start another instance.</summary>
    NewWindow,

    /// <summary>Start it elevated.</summary>
    RunAsAdministrator,

    /// <summary>Show the program in File Explorer.</summary>
    OpenFileLocation,

    /// <summary>Close its one window.</summary>
    CloseWindow,

    /// <summary>Close all of its windows.</summary>
    CloseAllWindows,

    /// <summary>Open the folder of a stack.</summary>
    OpenFolder,

    /// <summary>Remove the folder stack.</summary>
    RemoveStack,

    /// <summary>Open the Recycle Bin.</summary>
    OpenRecycleBin,

    /// <summary>Empty the Recycle Bin (the shell asks first).</summary>
    EmptyRecycleBin,

    /// <summary>Open the dock's settings.</summary>
    DockSettings,
}

/// <summary>Clicks and right-click menus of the dock's slots.</summary>
public static class DockActions
{
    /// <summary>The click on <paramref name="item"/> with <paramref name="foreground"/> in front: an app not running
    /// starts, one window comes forward (or minimizes when already in front), several open the preview.</summary>
    public static DockClick Click(DockItem item, nint foreground)
    {
        ArgumentNullException.ThrowIfNull(item);
        return item.Kind switch
        {
            DockItemKind.Stack => new DockClick(DockClickKind.OpenStack),
            DockItemKind.RecycleBin => new DockClick(DockClickKind.OpenRecycleBin),
            DockItemKind.App when item.Windows.Count == 0 => item.Target.Length > 0 ? new DockClick(DockClickKind.Launch) : default,
            DockItemKind.App when item.Windows.Count == 1 => item.Windows[0] is var w && w.Handle == foreground && !w.Minimized
                ? new DockClick(DockClickKind.Minimize, w.Handle)
                : new DockClick(DockClickKind.Focus, w.Handle),
            DockItemKind.App => new DockClick(DockClickKind.Preview),
            _ => default,
        };
    }

    /// <summary>The right-click menu of <paramref name="item"/>, in display order.</summary>
    public static IReadOnlyList<DockMenuCommand> Menu(DockItem item)
    {
        ArgumentNullException.ThrowIfNull(item);
        var menu = new List<DockMenuCommand>();
        switch (item.Kind)
        {
            case DockItemKind.App:
                menu.Add(item.Pinned ? DockMenuCommand.Unpin : DockMenuCommand.Pin);
                if (item.Target.Length > 0)
                {
                    menu.Add(DockMenuCommand.NewWindow);
                }
                if (DockKeys.IsProgram(item.Target))
                {
                    menu.Add(DockMenuCommand.RunAsAdministrator);
                    menu.Add(DockMenuCommand.OpenFileLocation);
                }
                if (item.Windows.Count == 1)
                {
                    menu.Add(DockMenuCommand.CloseWindow);
                }
                else if (item.Windows.Count > 1)
                {
                    menu.Add(DockMenuCommand.CloseAllWindows);
                }
                break;
            case DockItemKind.Stack:
                menu.Add(DockMenuCommand.OpenFolder);
                menu.Add(DockMenuCommand.RemoveStack);
                break;
            case DockItemKind.RecycleBin:
                menu.Add(DockMenuCommand.OpenRecycleBin);
                if (item.Full)
                {
                    menu.Add(DockMenuCommand.EmptyRecycleBin);
                }
                break;
            default:
                return menu;
        }
        menu.Add(DockMenuCommand.DockSettings);
        return menu;
    }

    /// <summary>The menu text of <paramref name="command"/>.</summary>
    public static string Text(DockMenuCommand command) => command switch
    {
        DockMenuCommand.Pin => "Pin to Dock",
        DockMenuCommand.Unpin => "Unpin from Dock",
        DockMenuCommand.NewWindow => "New Window",
        DockMenuCommand.RunAsAdministrator => "Run as Administrator",
        DockMenuCommand.OpenFileLocation => "Open File Location",
        DockMenuCommand.CloseWindow => "Close Window",
        DockMenuCommand.CloseAllWindows => "Close All Windows",
        DockMenuCommand.OpenFolder => "Open Folder",
        DockMenuCommand.RemoveStack => "Remove from Dock",
        DockMenuCommand.OpenRecycleBin => "Open Recycle Bin",
        DockMenuCommand.EmptyRecycleBin => "Empty Recycle Bin…",
        DockMenuCommand.DockSettings => "Dock Settings",
        _ => "",
    };

    /// <summary>What a dropped path becomes: a program or shortcut is pinned, a folder becomes a stack.</summary>
    public static DockDrop Drop(string path, bool isFolder)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return DockDrop.Ignored;
        }
        if (isFolder)
        {
            return DockDrop.Stack;
        }
        return DockKeys.IsProgram(path) ? DockDrop.Pin : DockDrop.Ignored;
    }
}

/// <summary>What a path dropped on the dock becomes.</summary>
public enum DockDrop
{
    /// <summary>Nothing: the dock takes programs, shortcuts and folders.</summary>
    Ignored,

    /// <summary>A pinned app.</summary>
    Pin,

    /// <summary>A folder stack.</summary>
    Stack,
}

/// <summary>One entry of a folder stack's list.</summary>
/// <param name="Path">The entry's full path.</param>
/// <param name="Name">Its name.</param>
/// <param name="IsFolder">Whether it is a folder.</param>
/// <param name="Modified">When it last changed.</param>
public readonly record struct DockStackEntry(string Path, string Name, bool IsFolder, DateTimeOffset Modified);

/// <summary>A folder stack's list: the most recently changed entries first, hidden entries left out, capped.</summary>
public static class DockStacks
{
    /// <summary>The entries a stack shows.</summary>
    public static IReadOnlyList<DockStackEntry> Arrange(IEnumerable<DockStackEntry> entries, int max)
    {
        ArgumentNullException.ThrowIfNull(entries);
        return entries
            .Where(e => e.Name.Length > 0 && !e.Name.StartsWith('.') && !e.Name.Equals("desktop.ini", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(e => e.Modified)
            .ThenBy(e => e.Name, StringComparer.OrdinalIgnoreCase)
            .Take(Math.Max(0, max))
            .ToList();
    }
}
