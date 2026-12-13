using Flash.Kit.Apps;

namespace Flash.Kit.App;

/// <summary>How serious a status line is; danger lines are drawn in the danger colour.</summary>
public enum StatusTone
{
    /// <summary>Plain information.</summary>
    Secondary,
    /// <summary>Something is broken.</summary>
    Danger,
}

/// <summary>One status line: its text and tone.</summary>
public sealed record StatusLine(string Text, StatusTone Tone);

/// <summary>
/// The app's error states and the one status line shown for them, most serious first: start error,
/// hotkey, open, the last failed action, background, the app list, then a waiting update. The tray menu and the panel show the same line.
/// </summary>
public sealed class AppModel
{
    /// <summary>The "No results" line for a query with no rows.</summary>
    public static StatusLine NoResults { get; } = new("No results", StatusTone.Secondary);

    /// <summary>The core did not start, or does not match the app; null when it runs.</summary>
    public string? StartError { get; set; }

    /// <summary>The hotkey's problem in words; null when it is registered.</summary>
    public string? HotkeyError { get; set; }

    /// <summary>The last open's problem; null after a successful open.</summary>
    public OpenStatus? Open { get; set; }

    /// <summary>The last failed action's line; null after the next success of the same kind.</summary>
    public string? ActionError { get; set; }

    /// <summary>The core's last background error message; null until one happens.</summary>
    public string? BackgroundError { get; set; }

    /// <summary>The clipboard watcher's off line when it could not start; null while it watches.</summary>
    public string? ClipboardError { get; set; }

    /// <summary>The quiet line of an update waiting to be installed; null when none waits.</summary>
    public string? UpdateNotice { get; set; }

    /// <summary>What the app list looks like.</summary>
    public CatalogStatus Catalog { get; set; } = CatalogStatus.Ok;

    /// <summary>The most serious line, or null when nothing is wrong.</summary>
    public StatusLine? Current
    {
        get
        {
            if (StartError is { } start)
            {
                return new(start, StatusTone.Danger);
            }
            if (HotkeyError is { } hotkey)
            {
                return new(hotkey, StatusTone.Danger);
            }
            if (Open is { } open)
            {
                return new(open == OpenStatus.Gone ? "That app is no longer there" : "That app could not be opened", StatusTone.Secondary);
            }
            if (ActionError is { } action)
            {
                return new(action, StatusTone.Secondary);
            }
            if (BackgroundError is { } background)
            {
                return new($"Flash had a problem: {background}", StatusTone.Danger);
            }
            if (ClipboardError is { } clipboard)
            {
                return new(clipboard, StatusTone.Secondary);
            }
            return Catalog switch
            {
                CatalogStatus.NotRead => new("Flash could not read the app list", StatusTone.Secondary),
                CatalogStatus.NoApps => new("No apps were found", StatusTone.Secondary),
                // Least serious of all: any problem line is shown before the update.
                _ => UpdateNotice is { } update ? new(update, StatusTone.Secondary) : null,
            };
        }
    }
}
