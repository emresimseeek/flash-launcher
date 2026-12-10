using System.Diagnostics;
using System.Text;
using Flash.Core;

namespace Flash.Kit.Files;

/// <summary>What one window held when it was sent.</summary>
/// <param name="Records">Records sent.</param>
/// <param name="RescanDir">Folder rescans among them.</param>
/// <param name="ShortRescan">Folder rescans that stand in for short names.</param>
/// <param name="Collapsed">Whether a child's records were replaced by its rescan.</param>
/// <param name="RescanAll">Whether the window became one full rescan.</param>
/// <param name="Dropped">Events dropped before the core since the last window.</param>
public readonly record struct WindowCounts(int Records, int RescanDir, int ShortRescan, bool Collapsed, bool RescanAll, int Dropped);

/// <summary>
/// The records of one batch window, folded the way the core is cheapest to feed: a full rescan replaces
/// the window (the scan reads the disk), a child with more records than <see cref="CollapseAt"/> becomes
/// one rescan of that child, the same folder is never rescanned twice in one window, and the batch is
/// split only where the core's per-call limits require.
/// </summary>
public sealed class ChangeWindow
{
    /// <summary>Records for one child in one window above which that child is rescanned instead.</summary>
    public const int CollapseAt = 10_000;

    /// <summary>The core's records per call.</summary>
    public const int MaxRecords = 65_536;

    /// <summary>The core's text per call, in bytes.</summary>
    public const long MaxText = 64L * 1024 * 1024;

    private readonly List<(FileChange Change, string? Child, bool Short)> _items = [];
    private readonly Dictionary<string, int> _perChild = new(StringComparer.Ordinal);
    private bool _rescanAll;
    private bool _rescanAllShort;
    private int _dropped;

    /// <summary>Nothing waits to be sent.</summary>
    public bool IsEmpty => _items.Count == 0 && !_rescanAll && _dropped == 0;

    /// <summary>Records waiting.</summary>
    public int Count => _items.Count + (_rescanAll ? 1 : 0);

    /// <summary>Adds a record; <paramref name="child"/> is the core path of the child watch that saw it
    /// (null for a root's own watch).</summary>
    public void Add(FileChange change, string? child, bool shortRescan = false)
    {
        if (change.Kind == FileChangeKind.RescanAll)
        {
            _rescanAll = true;
            _rescanAllShort |= shortRescan;
            return;
        }
        _items.Add((change, child, shortRescan));
        if (child is not null)
        {
            _perChild[child] = _perChild.GetValueOrDefault(child) + 1;
        }
    }

    /// <summary>Counts events dropped before the core.</summary>
    public void Dropped(int count) => _dropped += count;

    /// <summary>Takes the window: the batches in send order, and what they held.</summary>
    public (IReadOnlyList<FileChange[]> Batches, WindowCounts Counts) Take()
    {
        var dropped = _dropped;
        _dropped = 0;
        if (_rescanAll)
        {
            var shortOne = _rescanAllShort;
            Reset();
            return ([[new FileChange(FileChangeKind.RescanAll, false, "", "")]], new WindowCounts(1, 0, shortOne ? 1 : 0, false, true, dropped));
        }
        var collapse = _perChild.Where(p => p.Value > CollapseAt).Select(p => p.Key).ToHashSet(StringComparer.Ordinal);
        var records = new List<FileChange>(_items.Count);
        var rescanned = new HashSet<string>(StringComparer.Ordinal);
        int rescanDir = 0, shortRescan = 0;
        foreach (var (change, child, isShort) in _items)
        {
            var record = change;
            if (child is not null && collapse.Contains(child))
            {
                record = new FileChange(FileChangeKind.RescanDirectory, true, child, "");
            }
            if (record.Kind == FileChangeKind.RescanDirectory)
            {
                if (!rescanned.Add(record.Path))
                {
                    continue;
                }
                rescanDir++;
                if (isShort && record.Path == change.Path)
                {
                    shortRescan++;
                }
            }
            records.Add(record);
        }
        Reset();
        return (Split(records), new WindowCounts(records.Count, rescanDir, shortRescan, collapse.Count > 0, false, dropped));
    }

    private void Reset()
    {
        _items.Clear();
        _perChild.Clear();
        _rescanAll = false;
        _rescanAllShort = false;
    }

    private static List<FileChange[]> Split(List<FileChange> records)
    {
        var batches = new List<FileChange[]>();
        var start = 0;
        long text = 0;
        for (var i = 0; i < records.Count; i++)
        {
            var size = (long)Encoding.UTF8.GetByteCount(records[i].Path) + Encoding.UTF8.GetByteCount(records[i].OldPath);
            if (i > start && (i - start >= MaxRecords || text + size > MaxText))
            {
                batches.Add([.. records.GetRange(start, i - start)]);
                start = i;
                text = 0;
            }
            text += size;
        }
        if (start < records.Count)
        {
            batches.Add([.. records.GetRange(start, records.Count - start)]);
        }
        return batches;
    }
}

/// <summary>
/// The only caller of the core's change call. Records arrive on the work loop; the first opens a
/// window, and when it closes the window goes out as one call (more only where the core's limits
/// require), so batches keep the OS's order. The cursor is always 0: the OS notifications have no
/// position to resume from.
/// </summary>
public sealed class ChangeFunnel : IChangeFunnel
{
    /// <summary>The batch window: the core's own debounce value.</summary>
    public static readonly TimeSpan Window = TimeSpan.FromMilliseconds(250);

    private readonly IWorkLoop _loop;
    private readonly Func<IReadOnlyList<FileChange>, int> _deliver;
    private readonly Action<string> _timing;
    private readonly ChangeWindow _window = new();
    private IDisposable? _closing;
    private long _firstAt;
    private bool _stopped;

    /// <summary>A funnel on <paramref name="loop"/>.</summary>
    /// <param name="loop">The loop every record arrives on.</param>
    /// <param name="deliver">Hands one batch to the core (the controller's gate).</param>
    /// <param name="timing">Timing lines (clocks and counts only).</param>
    public ChangeFunnel(IWorkLoop loop, Func<IReadOnlyList<FileChange>, int> deliver, Action<string> timing)
    {
        _loop = loop;
        _deliver = deliver;
        _timing = timing;
    }

    /// <summary>Raised on the loop after a window that held a full rescan went out.</summary>
    public event Action? SentRescanAll;

    /// <summary>Raised on the loop after every window that went out.</summary>
    public event Action? Sent;

    /// <summary>Windows sent so far.</summary>
    public int Windows { get; private set; }

    /// <summary>Records waiting in the open window (the tests read it).</summary>
    internal int Pending => _window.Count;

    /// <summary>Adds a record; on the loop.</summary>
    public void Add(FileChange change, string? child, bool shortRescan = false)
    {
        if (_stopped)
        {
            return;
        }
        _window.Add(change, child, shortRescan);
        Open();
    }

    /// <summary>Counts events dropped before the core; on the loop.</summary>
    public void Dropped(int count)
    {
        if (count > 0 && !_stopped)
        {
            _window.Dropped(count);
            Open();
        }
    }

    /// <summary>Sends what waits now instead of at the window's end; on the loop.</summary>
    public void Flush()
    {
        _closing?.Dispose();
        _closing = null;
        if (_window.IsEmpty)
        {
            return;
        }
        var (batches, counts) = _window.Take();
        foreach (var batch in batches)
        {
            _ = _deliver(batch);
        }
        Windows++;
        _timing($"files batch t_first={_firstAt} t_sent={Stopwatch.GetTimestamp()} records={counts.Records} rescan_dir={counts.RescanDir} short_rescan={counts.ShortRescan} collapsed={(counts.Collapsed ? 1 : 0)} rescan_all={(counts.RescanAll ? 1 : 0)} dropped={counts.Dropped}");
        if (counts.RescanAll)
        {
            SentRescanAll?.Invoke();
        }
        Sent?.Invoke();
    }

    /// <inheritdoc/>
    public int DrainAndStop(TimeSpan limit)
    {
        using var done = new ManualResetEventSlim();
        var cut = 0;
        _loop.Post(() =>
        {
            Flush();
            _stopped = true;
            done.Set();
        });
        if (!done.Wait(limit))
        {
            // The window was still going out; what it held is what the quit cut.
            cut = Math.Max(1, _window.Count);
            _stopped = true;
        }
        return cut;
    }

    private void Open()
    {
        if (_closing is not null)
        {
            return;
        }
        _firstAt = Stopwatch.GetTimestamp();
        _closing = _loop.After(Window, () =>
        {
            _closing = null;
            Flush();
        });
    }
}
