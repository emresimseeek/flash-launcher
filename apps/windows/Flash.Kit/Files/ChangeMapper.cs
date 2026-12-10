using Flash.Core;

namespace Flash.Kit.Files;

/// <summary>One record for the funnel.</summary>
/// <param name="Change">The record.</param>
/// <param name="ShortRescan">A folder rescan that stands in for a short name that could not be expanded.</param>
public readonly record struct Mapped(FileChange Change, bool ShortRescan = false);

/// <summary>
/// One OS event to the records the core takes. Every path is the root's core spelling joined with the
/// event's names through the one join helper, never the watcher's own full path (a lone rename half
/// would read as the watched folder plus a separator). A record that would break the core's rules is
/// never made: such an event becomes a folder rescan, a full rescan, or a counted drop.
/// </summary>
public sealed class ChangeMapper
{
    private readonly SkipRules _rules;
    private readonly IReadOnlyList<string> _ownKeys;
    private readonly ILongNames _longNames;

    /// <summary>A mapper over the core's rules.</summary>
    /// <param name="rules">The skip rules the walk follows.</param>
    /// <param name="ownFolders">Flash's own data and cache folders: whatever the skip list says, the index
    /// never follows its own writes.</param>
    /// <param name="longNames">Short-name expansion.</param>
    public ChangeMapper(SkipRules rules, IReadOnlyList<string> ownFolders, ILongNames longNames)
    {
        _rules = rules;
        _ownKeys = [.. ownFolders.Where(f => f.Length > 0).Select(f => EffectiveRoots.FolderKey(f.TrimEnd('\\')))];
        _longNames = longNames;
    }

    /// <summary>Events dropped before the core: below a skipped folder, in Flash's own folders, malformed
    /// or too long to name.</summary>
    public int Dropped { get; private set; }

    /// <summary>A file or folder appeared.</summary>
    public void Created(WatchSpec watch, string name, List<Mapped> into) => Single(watch, name, FileChangeKind.Created, into);

    /// <summary>A file or folder is gone.</summary>
    public void Deleted(WatchSpec watch, string name, List<Mapped> into) => Single(watch, name, FileChangeKind.Removed, into);

    /// <summary>A rename, or one half of one.</summary>
    public void Renamed(WatchSpec watch, string? oldName, string? newName, List<Mapped> into)
    {
        if (oldName is null && newName is null)
        {
            Dropped++;
            return;
        }
        if (newName is null)
        {
            Single(watch, oldName!, FileChangeKind.Removed, into);
            return;
        }
        if (oldName is null)
        {
            Single(watch, newName, FileChangeKind.Created, into);
            return;
        }
        var from = Resolve(watch, oldName);
        var to = Resolve(watch, newName);
        if (from.Kind == SideKind.Path && to.Kind == SideKind.Path)
        {
            into.Add(new Mapped(new FileChange(FileChangeKind.Renamed, false, to.Path, from.Path)));
            return;
        }
        // A side the core may not see stands alone: what left a skipped folder appears, what moved into
        // one goes, and a side that needs a rescan gets it.
        Emit(from, FileChangeKind.Removed, into);
        Emit(to, FileChangeKind.Created, into);
    }

    /// <summary>Whether a name component may be a short alias: a tilde before a digit, at most 12
    /// characters with an extension of at most 3. A longer one is never an alias.</summary>
    public static bool LooksShort(string component)
    {
        if (component.Length > 12)
        {
            return false;
        }
        var dot = component.LastIndexOf('.');
        if (dot >= 0 && component.Length - dot - 1 > 3)
        {
            return false;
        }
        for (var i = 0; i + 1 < component.Length; i++)
        {
            if (component[i] == '~' && char.IsAsciiDigit(component[i + 1]))
            {
                return true;
            }
        }
        return false;
    }

    private void Single(WatchSpec watch, string name, FileChangeKind kind, List<Mapped> into) =>
        Emit(Resolve(watch, name), kind, into);

    private void Emit(Side side, FileChangeKind kind, List<Mapped> into)
    {
        switch (side.Kind)
        {
            case SideKind.Path:
                into.Add(new Mapped(new FileChange(kind, false, side.Path, "")));
                break;
            case SideKind.Rescan:
                into.Add(new Mapped(new FileChange(FileChangeKind.RescanDirectory, true, side.Path, ""), side.Short));
                break;
            case SideKind.RescanAll:
                into.Add(new Mapped(new FileChange(FileChangeKind.RescanAll, false, "", ""), side.Short));
                break;
            default:
                Dropped++;
                break;
        }
    }

    private enum SideKind
    {
        Path,
        Rescan,
        RescanAll,
        Drop,
    }

    private readonly record struct Side(SideKind Kind, string Path = "", bool Short = false);

    private Side Resolve(WatchSpec watch, string name)
    {
        var parts = name.Split('\\');
        foreach (var part in parts)
        {
            if (part.Length == 0 || part == "." || part == "..")
            {
                return new Side(SideKind.Drop);
            }
        }
        // Below the root: the child (when the watch is a child's) and then the event's components; only
        // ancestors decide, since the skip rules apply to folders and a file may carry a skip name.
        var below = watch.Child is null ? parts : [watch.Child, .. parts];
        for (var i = 0; i < below.Length - 1; i++)
        {
            if (_rules.SkipsDir(below[i]) || SkipRules.IsPackage(below[i]))
            {
                return new Side(SideKind.Drop);
            }
        }
        var full = FilePaths.Join(watch.CorePath, name);
        if (IsOwn(full))
        {
            return new Side(SideKind.Drop);
        }
        if (parts.Any(LooksShort))
        {
            var expanded = Expand(watch, full);
            if (expanded is null)
            {
                return ParentRescan(watch, full);
            }
            full = expanded;
        }
        if (FilePaths.Utf8Bytes(full) > FilePaths.MaxRecordBytes)
        {
            return Nameable(watch, full);
        }
        return new Side(SideKind.Path, full);
    }

    // The expansion is taken only when it keeps the root's own spelling in front, so the record still
    // matches its root byte for byte.
    private string? Expand(WatchSpec watch, string full)
    {
        var expanded = _longNames.Expand(full);
        if (expanded is null || expanded.Length <= watch.CorePath.Length
            || !expanded.StartsWith(watch.CorePath, StringComparison.OrdinalIgnoreCase)
            || expanded[watch.CorePath.Length..].Contains(@"\\", StringComparison.Ordinal))
        {
            return null;
        }
        return watch.CorePath + expanded[watch.CorePath.Length..];
    }

    // A short name that cannot be expanded (always so once the entry is gone) costs a rescan of its
    // parent, so it never becomes a second row or a removal that finds nothing.
    private Side ParentRescan(WatchSpec watch, string full)
    {
        var parent = FilePaths.Parent(full);
        if (parent is null || parent.Length <= watch.Root.Length)
        {
            // A rescan of a root is a whole one-thread walk inside a batch; a full scan replaces it.
            return new Side(SideKind.RescanAll, Short: true);
        }
        var relative = parent[watch.CorePath.Length..].TrimStart('\\');
        if (relative.Split('\\').Any(LooksShort))
        {
            parent = Expand(watch, parent) ?? watch.CorePath;
        }
        if (parent.Length <= watch.Root.Length)
        {
            return new Side(SideKind.RescanAll, Short: true);
        }
        return FilePaths.Utf8Bytes(parent) > FilePaths.MaxRecordBytes ? Nameable(watch, parent) : new Side(SideKind.Rescan, parent, Short: true);
    }

    // Past the core's per-path limit the event is never sent as is: the deepest ancestor the core can
    // take is rescanned instead, a full scan when that is the root, a counted drop when even the root
    // is too long.
    private Side Nameable(WatchSpec watch, string full)
    {
        if (FilePaths.Utf8Bytes(watch.Root) > FilePaths.MaxRecordBytes)
        {
            return new Side(SideKind.Drop);
        }
        var at = full;
        while (FilePaths.Utf8Bytes(at) > FilePaths.MaxRecordBytes)
        {
            var up = FilePaths.Parent(at);
            if (up is null || up.Length <= watch.Root.Length)
            {
                return new Side(SideKind.RescanAll);
            }
            at = up;
        }
        return at.Length <= watch.Root.Length ? new Side(SideKind.RescanAll) : new Side(SideKind.Rescan, at);
    }

    private bool IsOwn(string full)
    {
        if (_ownKeys.Count == 0)
        {
            return false;
        }
        var key = EffectiveRoots.FolderKey(full);
        return _ownKeys.Any(own => key == own || EffectiveRoots.IsUnder(key, own));
    }
}
