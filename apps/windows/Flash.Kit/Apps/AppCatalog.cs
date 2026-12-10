using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Apps;

/// <summary>What the app list looks like to the user, for the status line.</summary>
public enum CatalogStatus
{
    /// <summary>Nothing to say.</summary>
    Ok,
    /// <summary>No enumeration has worked yet.</summary>
    NotRead,
    /// <summary>The first enumeration found no apps.</summary>
    NoApps,
}

/// <summary>The entries an applied scan added or changed, and the ids it removed.</summary>
public sealed record CatalogChange(IReadOnlyList<AppEntry> AddedOrChanged, IReadOnlyList<string> Removed)
{
    /// <summary>No change.</summary>
    public static CatalogChange None { get; } = new([], []);
}

/// <summary>
/// One state per app id, owned by the UI thread. Every scan is diffed against it and only the
/// difference goes to the core: a changed id is sent once as added (never removed and added), and an id
/// is removed only when no copy of it is left. A failed scan changes nothing, so a passing shell failure
/// never wipes the core's list.
/// </summary>
public sealed class AppCatalog(ICoreClient core, string ownId)
{
    private Dictionary<string, Chosen> _state = new(StringComparer.OrdinalIgnoreCase);
    private bool _hasState;
    private bool _dirty;
    private readonly HashSet<string> _demoted = new(StringComparer.OrdinalIgnoreCase);

    // Kind is the one the scan gave, before any demotion: a patch hands kept entries back to Choose
    // as a scan would, so the filter and the demotion run on them exactly as they did then.
    private sealed record Chosen(AppEntry Entry, AppRecord Record, AppKind Kind);

    /// <summary>What the status line should say about the app list.</summary>
    public CatalogStatus Status { get; private set; } = CatalogStatus.Ok;

    /// <summary>The chosen entries.</summary>
    public IEnumerable<AppEntry> Entries => _state.Values.Select(c => c.Entry);

    /// <summary>Whether the next scan sends a full sync because the last call to the core failed.</summary>
    public bool Dirty => _dirty;

    /// <summary>The chosen entry for <paramref name="id"/>, or null.</summary>
    public AppEntry? Find(string id) => _state.TryGetValue(id, out var c) ? c.Entry : null;

    /// <summary>Applies one enumeration and tells the core what changed.</summary>
    public CatalogChange Apply(AppScan scan)
    {
        switch (scan)
        {
            case AppScan.Failed f:
                AppLog.Error($"apps not read hr=0x{f.HResult:X8}");
                return Kept();
            case AppScan.TimedOut:
                AppLog.Error("apps not read timeout");
                return Kept();
            case AppScan.Done done:
                return Apply(done);
            default:
                return CatalogChange.None;
        }
    }

    // A failed scan keeps the last state; with none yet, the user is told the list could not be read.
    private CatalogChange Kept()
    {
        if (!_hasState)
        {
            Status = CatalogStatus.NotRead;
        }
        return CatalogChange.None;
    }

    /// <summary>
    /// A packaged-looking id whose activation failed but opened as classic is classic from now on. Kept
    /// apart from the state, because every scan classifies its entries again by the shape of their id.
    /// </summary>
    public void MarkClassic(string id)
    {
        _ = _demoted.Add(id);
        if (_state.TryGetValue(id, out var c) && c.Entry.Kind == AppKind.Packaged)
        {
            _state[id] = c with { Entry = c.Entry with { Kind = AppKind.Classic } };
        }
    }

    /// <summary>
    /// Replaces the entries of the read families (ids "family!...", any kind, so a demoted one too) and
    /// sends only the difference, through the same rules as a full scan. Null before the first full
    /// scan, or when a family could not be read: the caller then runs the full scan.
    /// </summary>
    public CatalogChange? Patch(AppScan.Packages read)
    {
        if (!_hasState || read.Families.Any(f => f.Problem != FamilyProblem.None))
        {
            return null;
        }
        var families = new HashSet<string>(read.Families.Select(f => f.FamilyName), StringComparer.OrdinalIgnoreCase);
        var kept = _state.Values.Where(c => !InFamily(c.Entry.Id, families)).Select(c => c.Entry with { Kind = c.Kind });
        return Apply(new AppScan.Done([.. kept, .. read.Families.SelectMany(f => f.Entries)], 0));
    }

    private static bool InFamily(string id, HashSet<string> families)
    {
        var bang = id.IndexOf('!', StringComparison.Ordinal);
        return bang > 0 && families.Contains(id[..bang]);
    }

    private CatalogChange Apply(AppScan.Done done)
    {
        if (done.Entries.Count == 0 && _hasState && _state.Count > 0)
        {
            // Start's app list is never empty for a signed-in user: an empty answer is a failure.
            AppLog.Error("apps not read empty");
            return Kept();
        }
        var next = Choose(done);
        var change = Diff(_state, next);
        var full = !_hasState || _dirty;
        _state = next;
        _hasState = true;
        Status = next.Count == 0 && done.Entries.Count == 0 ? CatalogStatus.NoApps : CatalogStatus.Ok;
        try
        {
            if (full)
            {
                core.AppsSync([.. next.Values.Select(c => c.Record)]);
            }
            else if (change.AddedOrChanged.Count > 0 || change.Removed.Count > 0)
            {
                core.AppsChanged([.. change.AddedOrChanged.Select(e => next[e.Id].Record)], change.Removed);
            }
            _dirty = false;
        }
        catch (FlashException e)
        {
            // The state stays the scan's; the next scan sends all of it again.
            AppLog.Error($"apps sync failed kind={e.Kind}");
            _dirty = true;
        }
        if (full)
        {
            AppLog.Info($"apps synced count={next.Count} skipped={done.SkippedWithoutId}");
            return new CatalogChange([.. next.Values.Select(c => c.Entry)], change.Removed);
        }
        return change;
    }

    private Dictionary<string, Chosen> Choose(AppScan.Done done)
    {
        var next = new Dictionary<string, Chosen>(StringComparer.OrdinalIgnoreCase);
        var dropped = new Dictionary<string, int>();
        var overLimit = 0;
        foreach (var entry in done.Entries)
        {
            if (string.Equals(entry.Id, ownId, StringComparison.OrdinalIgnoreCase) || next.ContainsKey(entry.Id))
            {
                continue;
            }
            if (AppFilter.DroppedBy(entry) is { } rule)
            {
                dropped[rule.Name] = dropped.GetValueOrDefault(rule.Name) + 1;
                continue;
            }
            if (AppRecords.From(entry) is not { } record)
            {
                overLimit++;
                continue;
            }
            var chosen = entry.Kind == AppKind.Packaged && _demoted.Contains(entry.Id) ? entry with { Kind = AppKind.Classic } : entry;
            next[entry.Id] = new Chosen(chosen, record, entry.Kind);
        }
        if (dropped.Count > 0 || overLimit > 0)
        {
            AppLog.Info($"apps dropped {string.Join(' ', dropped.Select(d => $"{d.Key}={d.Value}"))} over_limit={overLimit}");
        }
        return next;
    }

    private static CatalogChange Diff(Dictionary<string, Chosen> old, Dictionary<string, Chosen> next)
    {
        var added = new List<AppEntry>();
        foreach (var (id, chosen) in next)
        {
            if (!old.TryGetValue(id, out var before) || !SameRecord(before.Record, chosen.Record) || before.Entry.IconVersion != chosen.Entry.IconVersion)
            {
                added.Add(chosen.Entry);
            }
        }
        var removed = old.Keys.Where(id => !next.ContainsKey(id)).ToList();
        return new CatalogChange(added, removed);
    }

    private static bool SameRecord(AppRecord a, AppRecord b) =>
        a.StableId == b.StableId && a.Name == b.Name && a.Launch == b.Launch && a.IconKey == b.IconKey
        && a.ModifiedMs == b.ModifiedMs && a.AltNames.SequenceEqual(b.AltNames);
}
