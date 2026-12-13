using Flash.Kit.Calendar;
using Flash.Kit.Focus;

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
    /// <summary>Freeze the screen to select and annotate a screenshot.</summary>
    QuickCapture,
    /// <summary>Open the data folder that holds config.toml.</summary>
    OpenSettingsFolder,
    /// <summary>Open the log folder.</summary>
    OpenLogFolder,
    /// <summary>Quit Flash.</summary>
    Quit,
    /// <summary>Open the Calendar window at the event the item's argument names (empty: no event).</summary>
    OpenCalendar,
    /// <summary>Open the https join link in the item's argument.</summary>
    JoinMeeting,
    /// <summary>Show the panel in My Schedule.</summary>
    OpenSchedule,
    /// <summary>Queue a calendar sync.</summary>
    RefreshCalendars,
    /// <summary>Pause a running Focus session, or resume a paused one.</summary>
    FocusPauseResume,
    /// <summary>Snooze Focus for the policy's length.</summary>
    FocusSnooze,
    /// <summary>Complete the Focus session now.</summary>
    FocusComplete,
    /// <summary>Open the Flash MCP Hub window.</summary>
    OpenMcpHub,
    /// <summary>Start or stop the Flash MCP Gateway.</summary>
    McpToggleGateway,
}

/// <summary>Compact MCP Gateway status shown in the tray menu when MCP Hub is enabled.</summary>
/// <param name="Title">Status line such as "MCP Gateway: Running (:8137)".</param>
/// <param name="IsRunning">Whether the gateway is currently running or attached.</param>
/// <param name="IsAttached">Whether Flash is attached to an external mcpgw daemon.</param>
public sealed record McpTrayStatus(string Title, bool IsRunning, bool IsAttached = false);

/// <summary>One menu row; a separator has no title. <paramref name="Checked"/> draws a check mark, and
/// <paramref name="Argument"/> carries what the command acts on (an event key, a link).</summary>
public sealed record TrayMenuItem(string? Title, TrayCommand Command, bool Enabled, bool Checked = false, string Argument = "")
{
    /// <summary>Whether this row is a separator.</summary>
    public bool IsSeparator => Title is null;

    /// <summary>The title as a Win32 menu takes it: a single ampersand there marks the access key and is not
    /// drawn, so a literal one is doubled.</summary>
    public string? MenuText => Title?.Replace("&", "&&", StringComparison.Ordinal);
}

/// <summary>The tray menu, in the Mac menu's order, built from the app's state.</summary>
public static class TrayMenuModel
{
    /// <summary>The items for the registered combo's display text (null when none is held), the status
    /// line (null when all is well), the known-holder note (null when none), the snippet expand setting
    /// (null without a core, which hides its item), the calendar's Up Next (null when nothing is up next) and the
    /// running Focus session (null when none, or its countdown is hidden).</summary>
    public static IReadOnlyList<TrayMenuItem> Items(string? registeredCombo, string? status, string? holderNote, bool? expandOn = null, CalendarTrayUpNext? upNext = null, FocusTrayStatus? focus = null, McpTrayStatus? mcp = null)
    {
        var items = new List<TrayMenuItem>();
        if (focus is not null)
        {
            AddFocus(items, focus);
        }
        if (upNext is not null)
        {
            AddUpNext(items, upNext);
        }
        if (mcp is not null)
        {
            AddMcp(items, mcp);
        }
        items.Add(new(registeredCombo is null ? "Open Flash" : $"Open Flash ({registeredCombo})", TrayCommand.OpenFlash, true));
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
        items.Add(new("Quick Screenshot & Annotate", TrayCommand.QuickCapture, true));
        items.Add(new(null, TrayCommand.None, false));
        items.Add(new("Open Settings Folder", TrayCommand.OpenSettingsFolder, true));
        items.Add(new("Open Log Folder", TrayCommand.OpenLogFolder, true));
        items.Add(new("Quit Flash", TrayCommand.Quit, true));
        return items;
    }

    // A running session leads the menu, as its countdown leads the tray tooltip.
    private static void AddFocus(List<TrayMenuItem> items, FocusTrayStatus focus)
    {
        items.Add(new(focus.Title, TrayCommand.None, false));
        items.Add(new(focus.IsPaused ? "Resume Focus" : "Pause Focus", TrayCommand.FocusPauseResume, true));
        if (focus.CanSnooze && !focus.IsPaused)
        {
            items.Add(new("Snooze Focus", TrayCommand.FocusSnooze, true));
        }
        items.Add(new("Complete Focus", TrayCommand.FocusComplete, true));
        items.Add(new(null, TrayCommand.None, false));
    }

    // Up Next leads the menu, as the Mac's menu bar item stands apart from the app's own menu: the meeting,
    // its join link, the rest of today, then the ways into the calendar.
    private static void AddUpNext(List<TrayMenuItem> items, CalendarTrayUpNext upNext)
    {
        items.Add(new("Up Next", TrayCommand.None, false));
        items.Add(new(upNext.Next.Text, TrayCommand.OpenCalendar, true, Argument: upNext.Next.ItemKey));
        if (upNext.JoinTitle is { } join)
        {
            items.Add(new(join, TrayCommand.JoinMeeting, true, Argument: upNext.JoinUrl));
        }
        if (upNext.Later.Count > 0)
        {
            items.Add(new("Later Today", TrayCommand.None, false));
            items.AddRange(upNext.Later.Select(line => new TrayMenuItem(line.Text, TrayCommand.OpenCalendar, true, Argument: line.ItemKey)));
        }
        items.Add(new("Open Calendar", TrayCommand.OpenCalendar, true));
        items.Add(new("My Schedule", TrayCommand.OpenSchedule, true));
        items.Add(new("Refresh Calendars", TrayCommand.RefreshCalendars, true));
        items.Add(new(null, TrayCommand.None, false));
    }

    private static void AddMcp(List<TrayMenuItem> items, McpTrayStatus mcp)
    {
        items.Add(new(mcp.Title, TrayCommand.None, false));
        items.Add(new("Open MCP Hub…", TrayCommand.OpenMcpHub, true));
        var toggleLabel = mcp.IsAttached
            ? "Disconnect MCP Gateway"
            : mcp.IsRunning ? "Stop MCP Gateway" : "Start MCP Gateway";
        items.Add(new(toggleLabel, TrayCommand.McpToggleGateway, true, mcp.IsRunning));
        items.Add(new(null, TrayCommand.None, false));
    }
}
