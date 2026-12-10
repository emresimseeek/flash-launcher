namespace Flash.Kit.Files;

/// <summary>One watch the plan asks for.</summary>
/// <param name="Root">The root exactly as the core spells it; every record starts with it.</param>
/// <param name="Child">The top-level child's name for a child watch, or null for the root's own watch.</param>
/// <param name="Folder">The folder to open, in its long form.</param>
/// <param name="Recursive">Whether the subtree is watched too.</param>
public sealed record WatchSpec(string Root, string? Child, string Folder, bool Recursive)
{
    /// <summary>The watched folder in the core's spelling.</summary>
    public string CorePath => Child is null ? Root : FilePaths.Join(Root, Child);

    /// <summary>The root's own watch.</summary>
    public bool IsRoot => Child is null;
}

/// <summary>A built plan: the watches, and what it left unwatched.</summary>
/// <param name="Watches">Root watches and child watches, in config order.</param>
/// <param name="Virtual">Top-level folders left without a handle because opening them may fetch them.</param>
/// <param name="Unlisted">Roots whose children could not be listed (they get the root watch only).</param>
public sealed record PlanResult(IReadOnlyList<WatchSpec> Watches, int Virtual, int Unlisted);

/// <summary>
/// Which folders get which watch: per root, one watch on the root alone (files directly in it, and
/// its top-level children appearing, moving or going) and one watch over each top-level child the
/// core's walk enters. So a folder the walk never enters (AppData, a dot-folder, a link) costs nothing
/// while it churns, and an overflow is scoped to one child. A shared ceiling keeps thousands of
/// top-level folders from opening thousands of kernel buffers.
/// </summary>
public static class WatchPlan
{
    /// <summary>The number of child watches across all roots: 16 KB buffers that fit in 2 MB of
    /// kernel memory.</summary>
    public const int Ceiling = 128;

    /// <summary>The buffer a watch starts with.</summary>
    public const int StartBuffer = 16 * 1024;

    /// <summary>The largest buffer: the framework's own limit, and what a network share accepts.</summary>
    public const int MaxBuffer = 64 * 1024;

    /// <summary>Builds the plan.</summary>
    /// <param name="roots">The effective roots, in config order.</param>
    /// <param name="rules">The core's skip rules.</param>
    /// <param name="list">A root's top-level folders (in its long form), or null when it cannot be listed.</param>
    /// <param name="longForm">A root's long form for opening; the root itself when there is none.</param>
    /// <param name="ceiling">The child watches allowed across all roots.</param>
    public static PlanResult Build(RootSet roots, SkipRules rules, Func<string, IReadOnlyList<FolderEntry>?> list, Func<string, string> longForm, int ceiling = Ceiling)
    {
        var watches = new List<WatchSpec>();
        var used = 0;
        var virtualCount = 0;
        var unlisted = 0;
        foreach (var root in roots.Roots)
        {
            var open = longForm(root);
            var entries = list(open);
            if (entries is null)
            {
                unlisted++;
                watches.Add(new WatchSpec(root, null, open, false));
                continue;
            }
            var children = new List<string>();
            foreach (var entry in entries)
            {
                if (!entry.IsDirectory || entry.IsLink || !rules.Enters(entry.Name))
                {
                    continue;
                }
                if (entry.IsVirtual)
                {
                    virtualCount++;
                    continue;
                }
                children.Add(entry.Name);
            }
            if (used + children.Count > ceiling)
            {
                // One subtree watch instead; the mapper drops what lies below a skipped folder.
                watches.Add(new WatchSpec(root, null, open, true));
                continue;
            }
            used += children.Count;
            watches.Add(new WatchSpec(root, null, open, false));
            foreach (var child in children)
            {
                watches.Add(new WatchSpec(root, child, FilePaths.Join(open, child), true));
            }
        }
        return new PlanResult(watches, virtualCount, unlisted);
    }

    /// <summary>Whether a top-level entry the root watch saw appear gets a watch of its own: a folder the
    /// walk enters, not a link, not virtual.</summary>
    public static bool WatchesChild(FolderEntry entry, SkipRules rules) =>
        entry.IsDirectory && !entry.IsLink && !entry.IsVirtual && rules.Enters(entry.Name);
}
