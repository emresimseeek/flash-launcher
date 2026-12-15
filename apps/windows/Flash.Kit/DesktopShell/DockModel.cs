namespace Flash.Kit.DesktopShell;

/// <summary>An open top-level window as the dock groups it. The title is shown in the preview, never logged.</summary>
/// <param name="Handle">The window handle.</param>
/// <param name="ProcessId">Its process.</param>
/// <param name="AppId">The app id (AUMID) the window or its process carries, if any.</param>
/// <param name="ExePath">The program behind it, if it could be read.</param>
/// <param name="AppName">The app's display name.</param>
/// <param name="Title">The window's title.</param>
/// <param name="Minimized">Whether it is minimized.</param>
public readonly record struct DockWindow(nint Handle, uint ProcessId, string? AppId, string? ExePath, string AppName, string Title, bool Minimized)
{
    /// <summary>The key its app is grouped by: the app id when it has one, else the program path.</summary>
    public string Key => DockKeys.Of(AppId, ExePath);
}

/// <summary>What a dock slot holds.</summary>
public enum DockItemKind
{
    /// <summary>A pinned or running app.</summary>
    App,

    /// <summary>The line between the sections.</summary>
    Divider,

    /// <summary>A folder stack.</summary>
    Stack,

    /// <summary>The Recycle Bin.</summary>
    RecycleBin,
}

/// <summary>One slot of the dock.</summary>
/// <param name="Kind">What it holds.</param>
/// <param name="Key">The match key (apps), the folder (stacks), or a fixed name.</param>
/// <param name="Target">What opening it starts: a program, a shortcut, an app id link or a folder.</param>
/// <param name="Label">The name shown on hover.</param>
/// <param name="Pinned">Whether the app is pinned.</param>
/// <param name="Windows">The app's open windows, in the order they were found.</param>
/// <param name="Active">Whether one of them is in front.</param>
/// <param name="Full">For the Recycle Bin: whether it holds anything.</param>
public sealed record DockItem(DockItemKind Kind, string Key, string Target, string Label, bool Pinned, IReadOnlyList<DockWindow> Windows, bool Active, bool Full = false)
{
    /// <summary>The divider.</summary>
    public static DockItem Divider { get; } = new(DockItemKind.Divider, "divider", "", "", false, [], false);

    /// <summary>Whether the app has a window open.</summary>
    public bool Running => Windows.Count > 0;

    /// <inheritdoc />
    public bool Equals(DockItem? other) =>
        other is not null && Kind == other.Kind && Key == other.Key && Target == other.Target && Label == other.Label
        && Pinned == other.Pinned && Active == other.Active && Full == other.Full && Windows.SequenceEqual(other.Windows);

    /// <inheritdoc />
    public override int GetHashCode() => HashCode.Combine(Kind, Key, Pinned, Active, Full, Windows.Count);
}

/// <summary>How apps and windows are told apart: case-insensitive keys, an app id or a program path.</summary>
public static class DockKeys
{
    /// <summary>The Recycle Bin's slot key.</summary>
    public const string RecycleBin = "recycle-bin";

    /// <summary>The link that opens an installed app by its id.</summary>
    public const string AppsFolderPrefix = @"shell:AppsFolder\";

    /// <summary>The key form of <paramref name="value"/>: trimmed and lower case.</summary>
    public static string Normalize(string? value) => (value ?? "").Trim().ToLowerInvariant();

    /// <summary>The group key of a window: its app id when it has one, else its program.</summary>
    public static string Of(string? appId, string? exePath) =>
        !string.IsNullOrWhiteSpace(appId) ? Normalize(appId) : Normalize(exePath);

    /// <summary>Whether <paramref name="window"/> belongs to the app keyed <paramref name="key"/> (by app id or
    /// program, so an app that sets its own id still meets the pin made from its program).</summary>
    public static bool Matches(string key, DockWindow window) =>
        key.Length > 0 && (key == Normalize(window.AppId) || key == Normalize(window.ExePath));

    /// <summary>The app id an apps-folder link opens, or null for any other target.</summary>
    public static string? AppIdOf(string target) =>
        target.StartsWith(AppsFolderPrefix, StringComparison.OrdinalIgnoreCase) ? target[AppsFolderPrefix.Length..] : null;

    /// <summary>Whether <paramref name="target"/> names a program the shell can run elevated.</summary>
    public static bool IsProgram(string target) =>
        target.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) || target.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase);

    /// <summary>A readable name for a program known only by its file: the file name without its extension, and when
    /// that is all lower case (<c>goodbyedpi</c>, <c>my_tool</c>) each word capitalised, underscores as spaces.</summary>
    public static string ProgramName(string? path)
    {
        var stem = Path.GetFileNameWithoutExtension((path ?? "").TrimEnd('\\', '/'));
        if (stem.Any(char.IsUpper))
        {
            return stem;
        }
        var name = new System.Text.StringBuilder(stem.Length);
        var start = true;
        foreach (var raw in stem)
        {
            var c = raw == '_' ? ' ' : raw;
            name.Append(start && char.IsLetter(c) ? char.ToUpperInvariant(c) : c);
            start = c is ' ' or '-' or '.';
        }
        return name.ToString();
    }

    /// <summary>The pin that keeps a running app: its app id link when it has one, else its program.</summary>
    public static DockPin? PinFor(DockWindow window)
    {
        if (!string.IsNullOrWhiteSpace(window.AppId) && string.IsNullOrWhiteSpace(window.ExePath))
        {
            return new DockPin(AppsFolderPrefix + window.AppId, Normalize(window.AppId), window.AppName);
        }
        if (!string.IsNullOrWhiteSpace(window.AppId) && !string.IsNullOrWhiteSpace(window.ExePath)
            && window.ExePath.Contains(@"\WindowsApps\", StringComparison.OrdinalIgnoreCase))
        {
            // A packaged app's program cannot be started directly; its id can.
            return new DockPin(AppsFolderPrefix + window.AppId, Normalize(window.AppId), window.AppName);
        }
        return string.IsNullOrWhiteSpace(window.ExePath) ? null : new DockPin(window.ExePath, window.Key, window.AppName);
    }
}

/// <summary>Reordering the pinned list.</summary>
public static class DockOrder
{
    /// <summary>The list with the item at <paramref name="from"/> moved to <paramref name="to"/> (clamped); the
    /// same list when either index is outside it.</summary>
    public static IReadOnlyList<T> Move<T>(IReadOnlyList<T> items, int from, int to)
    {
        ArgumentNullException.ThrowIfNull(items);
        if (from < 0 || from >= items.Count || to < 0 || from == Math.Min(to, items.Count - 1))
        {
            return items;
        }
        var list = items.ToList();
        var item = list[from];
        list.RemoveAt(from);
        list.Insert(Math.Min(to, list.Count), item);
        return list;
    }

    /// <summary>The pins with <paramref name="pin"/> at <paramref name="index"/>; one already pinned moves there.</summary>
    public static IReadOnlyList<DockPin> Insert(IReadOnlyList<DockPin> pins, DockPin pin, int index)
    {
        ArgumentNullException.ThrowIfNull(pins);
        var list = pins.Where(p => p.MatchKey != pin.MatchKey).ToList();
        list.Insert(Math.Clamp(index, 0, list.Count), pin with { MatchKey = DockKeys.Normalize(pin.MatchKey) });
        return list;
    }
}

/// <summary>
/// The dock's slots: the pinned apps in their order (each with the windows it has open), then the running apps
/// nobody pinned in the order they first appeared, then the folder stacks and the Recycle Bin; a divider stands
/// between two sections that both hold something.
/// </summary>
public static class DockModel
{
    /// <summary>The slots for <paramref name="settings"/> and the open <paramref name="windows"/>.</summary>
    public static IReadOnlyList<DockItem> Build(DockSettings settings, IReadOnlyList<DockWindow> windows, nint foreground, bool recycleFull)
    {
        ArgumentNullException.ThrowIfNull(settings);
        ArgumentNullException.ThrowIfNull(windows);
        var claimed = new HashSet<nint>();
        var pinned = new List<DockItem>();
        foreach (var pin in settings.Pins)
        {
            var mine = windows.Where(w => !claimed.Contains(w.Handle) && DockKeys.Matches(pin.MatchKey, w)).ToList();
            claimed.UnionWith(mine.Select(w => w.Handle));
            pinned.Add(new DockItem(DockItemKind.App, pin.MatchKey, pin.Target, pin.Label, true, mine, mine.Exists(w => w.Handle == foreground)));
        }
        var running = new List<DockItem>();
        foreach (var group in windows.Where(w => !claimed.Contains(w.Handle) && w.Key.Length > 0).GroupBy(w => w.Key))
        {
            var mine = group.ToList();
            var first = mine[0];
            var target = DockKeys.PinFor(first)?.Target ?? first.ExePath ?? "";
            running.Add(new DockItem(DockItemKind.App, group.Key, target, first.AppName, false, mine, mine.Exists(w => w.Handle == foreground)));
        }
        var tail = settings.Stacks
            .Select(s => new DockItem(DockItemKind.Stack, DockKeys.Normalize(s), s, StackName(s), false, [], false))
            .ToList();
        if (settings.ShowRecycleBin)
        {
            tail.Add(new DockItem(DockItemKind.RecycleBin, DockKeys.RecycleBin, "shell:RecycleBinFolder", "Recycle Bin", false, [], false, recycleFull));
        }
        var items = new List<DockItem>();
        foreach (var section in new[] { pinned, running, tail })
        {
            if (section.Count == 0)
            {
                continue;
            }
            if (items.Count > 0)
            {
                items.Add(DockItem.Divider);
            }
            items.AddRange(section);
        }
        return items;
    }

    /// <summary>The name a folder stack shows: the folder's own name, or the drive for a root.</summary>
    public static string StackName(string folder)
    {
        var trimmed = (folder ?? "").TrimEnd('\\', '/');
        var name = Path.GetFileName(trimmed);
        return name.Length > 0 ? name : trimmed;
    }

    /// <summary>How many icon slots and dividers <paramref name="items"/> hold.</summary>
    public static (int Icons, int Dividers) Count(IReadOnlyList<DockItem> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        var dividers = items.Count(i => i.Kind == DockItemKind.Divider);
        return (items.Count - dividers, dividers);
    }

    /// <summary>The index in the pinned list that slot <paramref name="slot"/> stands for when something is dropped
    /// there: a pinned slot its own index, any later slot the end of the pinned list.</summary>
    public static int PinIndexAt(IReadOnlyList<DockItem> items, int slot)
    {
        ArgumentNullException.ThrowIfNull(items);
        var pinned = 0;
        for (var i = 0; i < items.Count && i < slot; i++)
        {
            if (items[i].Pinned)
            {
                pinned++;
            }
        }
        return pinned;
    }
}
