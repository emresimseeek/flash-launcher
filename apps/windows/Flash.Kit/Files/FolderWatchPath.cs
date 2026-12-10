using System.Diagnostics;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Files;

/// <summary>The watch path's counts, for the Files page and the tray.</summary>
/// <param name="Watching">Whether any watch runs.</param>
/// <param name="Unwatched">Folders indexed but checked only at start, wake or a settings change.</param>
/// <param name="Unreachable">Roots whose drive is not connected.</param>
public readonly record struct WatchCounts(bool Watching, int Unwatched, int Unreachable);

/// <summary>
/// The app's watch source: the plan's watches, their events mapped and funnelled, and what happens when
/// a watch overflows, stops, or its folder goes away. Everything runs on one work loop (the plan
/// worker and the funnel thread are the same thread), so a top-level folder's watch starts before its
/// record is queued, and a removed child's watch is disposed before its record is.
/// </summary>
public sealed class FolderWatchPath : IWatchSource
{
    private readonly IWorkLoop _loop;
    private readonly IFolderWatcherFactory _factory;
    private readonly IFolderSystem _fs;
    private readonly ILongNames _longNames;
    private readonly IReadOnlyList<string> _ownFolders;
    private readonly Action<string> _timing;
    private readonly Action<WatchCounts> _counts;
    private readonly Action<Action> _toOwner;
    private readonly IDeviceWatch? _devices;
    private readonly List<Active> _active = [];
    private readonly Dictionary<string, RootState> _roots = new(StringComparer.Ordinal);
    private readonly List<Mapped> _mapped = [];
    private ChangeMapper _mapper;
    private SkipRules _rules = new([], true);
    private RootSet _rootSet = new([], 0, 0);
    private int _bufferStart = WatchPlan.StartBuffer;
    private volatile bool _stopped;
    private int _plan;
    private int _childWatches;
    private int _virtual;
    private int _unlisted;
    private int _started, _failed, _stoppedCount, _recreated, _overflow, _unreachableCount;
    private bool _rescanAllSent;
    private bool _scanRunning;
    private bool _rescanAllOwed;
    private bool _resumeCovers;
    private IDisposable? _resumeWait;

    /// <summary>A watch path on <paramref name="loop"/>.</summary>
    /// <param name="loop">The plan worker and funnel thread.</param>
    /// <param name="factory">Starts watches.</param>
    /// <param name="fs">Listings and existence checks.</param>
    /// <param name="longNames">Short-name expansion.</param>
    /// <param name="ownFolders">Flash's own data and cache folders.</param>
    /// <param name="deliver">Hands a batch to the core (the controller's gate).</param>
    /// <param name="timing">Timing lines (clocks and counts only).</param>
    /// <param name="counts">The page's counts, called on the owner's thread.</param>
    /// <param name="toOwner">Runs a callback on the owner's thread (the UI thread in the app), never
    /// waiting for it.</param>
    /// <param name="devices">Device-removal notifications for removable roots, or null.</param>
    public FolderWatchPath(IWorkLoop loop, IFolderWatcherFactory factory, IFolderSystem fs, ILongNames longNames, IReadOnlyList<string> ownFolders,
        Func<IReadOnlyList<FileChange>, int> deliver, Action<string> timing, Action<WatchCounts> counts, Action<Action> toOwner, IDeviceWatch? devices = null)
    {
        _toOwner = toOwner;
        _loop = loop;
        _factory = factory;
        _fs = fs;
        _longNames = longNames;
        _ownFolders = ownFolders;
        _timing = timing;
        _counts = counts;
        _devices = devices;
        _mapper = new ChangeMapper(_rules, ownFolders, longNames);
        Funnel = new ChangeFunnel(loop, deliver, timing);
        Funnel.SentRescanAll += () => _rescanAllSent = true;
    }

    /// <inheritdoc/>
    public string Name => "watch";

    /// <summary>The funnel every record goes through.</summary>
    public ChangeFunnel Funnel { get; }

    /// <summary>The buffer each watch starts with (a probe switch can lower it).</summary>
    public int StartBuffer
    {
        get => _bufferStart;
        set => _bufferStart = Math.Clamp(value, 4096, WatchPlan.MaxBuffer);
    }

    /// <inheritdoc/>
    public void Start(RootSet roots, SkipRules rules, Action started) => _loop.Post(() =>
    {
        if (_stopped)
        {
            return;
        }
        StopAll();
        _plan++;
        _rootSet = roots;
        _rules = rules;
        _mapper = new ChangeMapper(rules, _ownFolders, _longNames);
        var plan = WatchPlan.Build(roots, rules, folder => _fs.Folders(folder, out _), LongForm);
        _virtual = plan.Virtual;
        _unlisted = plan.Unlisted;
        _childWatches = plan.Watches.Count(w => !w.IsRoot);
        foreach (var root in roots.Roots)
        {
            _roots[root] = new RootState(_fs.Volume(root));
        }
        foreach (var planned in plan.Watches)
        {
            Open(new Active(this, planned, _bufferStart));
        }
        foreach (var (root, state) in _roots)
        {
            Register(root, state);
        }
        Report();
        _toOwner(started);
    });

    /// <inheritdoc/>
    public void Stop()
    {
        _stopped = true;
        using var done = new ManualResetEventSlim();
        _loop.Post(() =>
        {
            StopAll();
            done.Set();
        });
        _ = done.Wait(TimeSpan.FromSeconds(1));
    }

    /// <inheritdoc/>
    public void OnIndexStatus(IndexStatus status) => _loop.Post(() =>
    {
        if (status.State == IndexState.Scanning)
        {
            if (!_scanRunning)
            {
                _scanRunning = true;
                // A scan that starts now reads every child after its overflow: nothing more is owed.
                foreach (var active in _active)
                {
                    active.ClearOwed();
                }
            }
            return;
        }
        if (status.State == IndexState.Loading)
        {
            return;
        }
        var ended = _scanRunning;
        _scanRunning = false;
        if (ended && _rescanAllSent)
        {
            _rescanAllSent = false;
            if (_rescanAllOwed)
            {
                _rescanAllOwed = false;
                AskRescanAll();
            }
        }
    });

    /// <inheritdoc/>
    public void OnResume() => _loop.Post(Resume);

    /// <inheritdoc/>
    public void OnSessionChanged(SessionChange change)
    {
        if (WakePolicy.Acts(change))
        {
            _loop.Post(Resume);
        }
    }

    /// <summary>A volume arrived: a root that was not connected is watched again and, once its watches
    /// run, one full scan brings its rows back.</summary>
    public void OnVolumeArrival() => _loop.Post(() =>
    {
        if (_stopped)
        {
            return;
        }
        var back = false;
        foreach (var (root, state) in _roots.ToList())
        {
            if (state.Unreachable && _fs.Reach(root) == Reach.Present)
            {
                state.Unreachable = false;
                Rewatch(root);
                Register(root, state);
                back = true;
            }
        }
        if (back)
        {
            AskRescanAll();
            Report();
        }
    });

    /// <summary>Watches that run now (for tests and the probe).</summary>
    internal int Running => _active.Count(a => a.Watcher is not null);

    // Every watch disposed; events already in flight are dropped by their plan number.
    private void StopAll()
    {
        _resumeWait?.Dispose();
        _resumeWait = null;
        foreach (var active in _active)
        {
            active.Close();
        }
        _active.Clear();
        foreach (var state in _roots.Values)
        {
            state.Device?.Dispose();
            state.Device = null;
        }
        _roots.Clear();
    }

    private string LongForm(string root) => _longNames.Expand(root) ?? root;

    private void Open(Active active)
    {
        _active.Add(active);
        var watcher = _factory.Start(active.Spec.Folder, active.Spec.Recursive, active.Buffer, active, out var error);
        if (watcher is not null)
        {
            active.Attach(watcher, _plan);
            _started++;
            return;
        }
        _failed++;
        switch (_fs.Reach(active.Spec.Folder))
        {
            case Reach.Present:
                // Not watchable here (no support in the file system, access denied): every scan still
                // indexes it.
                active.State = WatchState.Waiting;
                AppLog.Warn($"files watch not started error={error}");
                break;
            case Reach.Unreachable:
                Unreachable(active.Spec.Root);
                break;
            default:
                active.State = WatchState.Gone;
                break;
        }
    }

    private void Register(string root, RootState state)
    {
        if (_devices is null || state.Kind != VolumeKind.Removable || state.Device is not null || state.Unreachable)
        {
            return;
        }
        state.Device = _devices.Register(root, new DeviceEvents(this, root, _plan));
        if (state.Device is null)
        {
            AppLog.Warn("files device notification not registered");
        }
    }

    private void Report()
    {
        _timing($"files watch started={_started} failed={_failed} stopped={_stoppedCount} recreated={_recreated} overflow={_overflow} unreachable={_unreachableCount}");
        var waiting = _active.Count(a => a.State == WatchState.Waiting);
        var counts = new WatchCounts(_active.Any(a => a.Watcher is not null), waiting + _virtual + _unlisted, _roots.Values.Count(r => r.Unreachable));
        _toOwner(() => _counts(counts));
    }

    private void Queue(List<Mapped> mapped, string? child)
    {
        foreach (var m in mapped)
        {
            Funnel.Add(m.Change, child, m.ShortRescan);
        }
        mapped.Clear();
    }

    private void Event(Active active, int plan, Action<List<Mapped>> map)
    {
        if (_stopped || plan != _plan || active.Watcher is null)
        {
            return;
        }
        var before = _mapper.Dropped;
        map(_mapped);
        Funnel.Dropped(_mapper.Dropped - before);
        Queue(_mapped, active.Spec.IsRoot ? null : active.Spec.CorePath);
    }

    private void OnCreated(Active active, int plan, string name) => Event(active, plan, into =>
    {
        if (active.Spec.IsRoot && !active.Spec.Recursive)
        {
            // Its watch first, so the core's walk of the new folder and the watch cover it together.
            WatchNewChild(active.Spec, name);
        }
        _mapper.Created(active.Spec, name, into);
    });

    private void OnDeleted(Active active, int plan, string name) => Event(active, plan, into =>
    {
        if (active.Spec.IsRoot && !active.Spec.Recursive)
        {
            CloseChild(active.Spec.Root, name);
        }
        _mapper.Deleted(active.Spec, name, into);
    });

    private void OnRenamed(Active active, int plan, string? oldName, string? newName) => Event(active, plan, into =>
    {
        if (active.Spec.IsRoot && !active.Spec.Recursive)
        {
            if (oldName is not null)
            {
                CloseChild(active.Spec.Root, oldName);
            }
            if (newName is not null)
            {
                WatchNewChild(active.Spec, newName);
            }
        }
        _mapper.Renamed(active.Spec, oldName, newName, into);
    });

    private void WatchNewChild(WatchSpec root, string name)
    {
        if (name.Contains('\\', StringComparison.Ordinal) || _active.Any(a => a.Spec.Root == root.Root && a.Spec.Child is { } c && c.Equals(name, StringComparison.OrdinalIgnoreCase)))
        {
            return;
        }
        if (_fs.Entry(FilePaths.Join(root.Folder, name)) is not { } entry || !WatchPlan.WatchesChild(entry, _rules))
        {
            return;
        }
        if (_childWatches >= WatchPlan.Ceiling)
        {
            // Past the ceiling the folder is still indexed by the core's walk of it and by every scan.
            _virtual++;
            Report();
            return;
        }
        _childWatches++;
        Open(new Active(this, new WatchSpec(root.Root, entry.Name, FilePaths.Join(root.Folder, entry.Name), true), _bufferStart));
        Report();
    }

    private void CloseChild(string root, string name)
    {
        var child = _active.FirstOrDefault(a => a.Spec.Root == root && a.Spec.Child is { } c && c.Equals(name, StringComparison.OrdinalIgnoreCase));
        if (child is null)
        {
            return;
        }
        child.Close();
        _ = _active.Remove(child);
        _childWatches--;
        Report();
    }

    private void OnOverflow(Active active, int plan)
    {
        if (_stopped || plan != _plan || active.Watcher is null)
        {
            return;
        }
        _overflow++;
        if (active.Spec.IsRoot)
        {
            AskRescanAll();
        }
        else
        {
            var raised = RescanPolicy.RaisedBuffer(active.Buffer);
            if (raised != active.Buffer)
            {
                // The size first: setting it restarts the watch, and the rescan must cover the gap.
                active.Buffer = raised;
                active.Watcher.BufferBytes = raised;
            }
            if (active.Owed)
            {
                active.Again(_loop, () => SendLost(active));
            }
            else
            {
                SendLost(active);
            }
        }
        Report();
    }

    private void SendLost(Active active)
    {
        var record = RescanPolicy.LostEvents(active.Spec);
        if (record.Kind == FileChangeKind.RescanAll)
        {
            AskRescanAll();
            return;
        }
        active.Owed = true;
        Funnel.Add(record, active.Spec.CorePath);
    }

    // At most one full scan in flight: a request while one waits is merged into it, and requests while
    // its walk runs become one more after it ends.
    private void AskRescanAll()
    {
        if (_rescanAllSent && _scanRunning)
        {
            _rescanAllOwed = true;
            return;
        }
        if (_rescanAllSent)
        {
            return;
        }
        Funnel.Add(new FileChange(FileChangeKind.RescanAll, false, "", ""), null);
    }

    private void OnFailed(Active active, int plan, int error)
    {
        if (_stopped || plan != _plan || active.Watcher is null)
        {
            return;
        }
        active.Detach();
        _stoppedCount++;
        if (error == 1022)
        {
            // The OS could not record every change: counted with the overflows.
            _overflow++;
        }
        AppLog.Warn($"files watch stopped error={error}");
        switch (_fs.Reach(active.Spec.Folder))
        {
            case Reach.Present:
                active.State = WatchState.Retrying;
                active.Tries = 0;
                ScheduleRetry(active);
                break;
            case Reach.Gone:
                FoundGone(active);
                break;
            default:
                Unreachable(active.Spec.Root);
                break;
        }
        Report();
    }

    private void FoundGone(Active active)
    {
        active.State = WatchState.Gone;
        active.Close();
        Funnel.Add(RescanPolicy.Gone(active.Spec), active.Spec.IsRoot ? null : active.Spec.CorePath);
        if (active.Spec.IsRoot)
        {
            foreach (var other in _active.Where(a => a.Spec.Root == active.Spec.Root && !a.Spec.IsRoot))
            {
                other.Close();
                other.State = WatchState.Gone;
            }
        }
    }

    // Nothing is sent for a root whose drive is away: a rescan there would empty it. Every watch under
    // it lets go of the drive, and a device arrival, a wake or a settings change brings them back.
    private void Unreachable(string root)
    {
        if (!_roots.TryGetValue(root, out var state) || state.Unreachable)
        {
            return;
        }
        state.Unreachable = true;
        _unreachableCount++;
        foreach (var active in _active.Where(a => a.Spec.Root == root))
        {
            active.Close();
            active.State = WatchState.Unreachable;
        }
        state.Device?.Dispose();
        state.Device = null;
    }

    private void ScheduleRetry(Active active)
    {
        active.Tries++;
        var plan = _plan;
        active.Retry = _loop.After(RescanPolicy.Delay(active.Tries), () =>
        {
            active.Retry = null;
            if (plan == _plan && !_stopped && active.State == WatchState.Retrying)
            {
                TryAgain(active, ownRescan: !_resumeCovers);
            }
        });
    }

    private void TryAgain(Active active, bool ownRescan)
    {
        switch (_fs.Reach(active.Spec.Folder))
        {
            case Reach.Gone:
                FoundGone(active);
                Report();
                return;
            case Reach.Unreachable:
                Unreachable(active.Spec.Root);
                Report();
                return;
            default:
                break;
        }
        var watcher = _factory.Start(active.Spec.Folder, active.Spec.Recursive, active.Buffer, active, out var error);
        if (watcher is not null)
        {
            active.Attach(watcher, _plan);
            active.State = WatchState.Running;
            _recreated++;
            if (ownRescan)
            {
                SendLost(active);
            }
            Report();
            return;
        }
        if (active.Tries >= RescanPolicy.MaxTries)
        {
            active.State = WatchState.Waiting;
            AppLog.Warn($"files watch given up error={error} tries={active.Tries}");
            Report();
            return;
        }
        ScheduleRetry(active);
    }

    private void Rewatch(string root)
    {
        foreach (var old in _active.Where(a => a.Spec.Root == root).ToList())
        {
            old.Close();
            _ = _active.Remove(old);
            if (!old.Spec.IsRoot)
            {
                _childWatches--;
            }
        }
        var plan = WatchPlan.Build(new RootSet([root], 0, 0), _rules, folder => _fs.Folders(folder, out _), LongForm, WatchPlan.Ceiling - _childWatches);
        foreach (var planned in plan.Watches)
        {
            if (!planned.IsRoot)
            {
                _childWatches++;
            }
            Open(new Active(this, planned, _bufferStart));
        }
    }

    // Every resume: stopped watches are tried again at once (those back before the full scan need no
    // rescan of their own), gone folders get their record, then one full scan; it waits for removable
    // and network roots that were there, since a scan before they answer would empty them.
    private void Resume()
    {
        if (_stopped)
        {
            return;
        }
        _resumeWait?.Dispose();
        _resumeCovers = true;
        foreach (var active in _active.Where(a => a.State is WatchState.Retrying or WatchState.Waiting).ToList())
        {
            active.Retry?.Dispose();
            active.Retry = null;
            active.Tries = 0;
            active.State = WatchState.Retrying;
            TryAgain(active, ownRescan: false);
        }
        // A root found gone earlier may be back: its watches start before the full scan below.
        foreach (var root in _active.Where(a => a.Spec.IsRoot && a.State == WatchState.Gone).Select(a => a.Spec.Root).ToList())
        {
            if (_fs.Reach(root) == Reach.Present)
            {
                Rewatch(root);
            }
        }
        foreach (var (root, state) in _roots.ToList())
        {
            if (state.Unreachable && _fs.Reach(root) == Reach.Present)
            {
                state.Unreachable = false;
                Rewatch(root);
                Register(root, state);
            }
        }
        var waitFor = _roots.Where(r => !r.Value.Unreachable && WakePolicy.WaitsFor(r.Value.Kind)).Select(r => r.Key).ToList();
        var until = _loop.Now + (long)(RescanPolicy.RemovableWait.TotalSeconds * Stopwatch.Frequency);
        WaitThenScan(waitFor, until);
    }

    private void WaitThenScan(List<string> waitFor, long until)
    {
        _ = waitFor.RemoveAll(root => _fs.Reach(root) == Reach.Present);
        if (waitFor.Count > 0 && _loop.Now < until)
        {
            _resumeWait = _loop.After(TimeSpan.FromSeconds(1), () => WaitThenScan(waitFor, until));
            return;
        }
        _resumeWait = null;
        _resumeCovers = false;
        _timing($"files resume waited={waitFor.Count} t={Stopwatch.GetTimestamp()}");
        AskRescanAll();
        Report();
    }

    private void QueryRemove(string root, int plan)
    {
        // The registration stays: it is what tells whether the removal went ahead or was cancelled.
        if (plan != _plan || !_roots.ContainsKey(root))
        {
            return;
        }
        foreach (var active in _active.Where(a => a.Spec.Root == root))
        {
            active.Close();
            active.State = WatchState.Unreachable;
        }
        Report();
    }

    private void QueryRemoveFailed(string root, int plan)
    {
        if (plan != _plan || !_roots.ContainsKey(root))
        {
            return;
        }
        Rewatch(root);
        foreach (var active in _active.Where(a => a.Spec.Root == root && !a.Spec.IsRoot && a.Watcher is not null))
        {
            Funnel.Add(new FileChange(FileChangeKind.RescanDirectory, true, active.Spec.CorePath, ""), active.Spec.CorePath);
        }
        Report();
    }

    private void RemoveComplete(string root, int plan)
    {
        if (plan == _plan)
        {
            Unreachable(root);
            Report();
        }
    }

    private enum WatchState
    {
        Running,
        Retrying,
        Waiting,
        Gone,
        Unreachable,
    }

    private sealed class RootState(VolumeKind kind)
    {
        public VolumeKind Kind { get; } = kind;

        public bool Unreachable { get; set; }

        public IDisposable? Device { get; set; }
    }

    private sealed class DeviceEvents(FolderWatchPath path, string root, int plan) : IDeviceEvents
    {
        // The system waits for this call: the watches on the device are closed before it returns.
        public void QueryRemove() => path.OnLoopAndWait(() => path.QueryRemove(root, plan));

        public void QueryRemoveFailed() => path._loop.Post(() => path.QueryRemoveFailed(root, plan));

        public void RemoveComplete() => path._loop.Post(() => path.RemoveComplete(root, plan));
    }

    private void OnLoopAndWait(Action work)
    {
        using var done = new ManualResetEventSlim();
        _loop.Post(() =>
        {
            try
            {
                work();
            }
            finally
            {
                done.Set();
            }
        });
        if (!done.Wait(TimeSpan.FromSeconds(2)))
        {
            AppLog.Warn("files device removal not answered in time");
        }
    }

    private sealed class Active(FolderWatchPath path, WatchSpec spec, int buffer) : IWatchEvents
    {
        private int _plan = -1;
        private IDisposable? _quiet;
        private bool _again;

        public WatchSpec Spec { get; } = spec;

        public int Buffer { get; set; } = buffer;

        public IFolderWatcher? Watcher { get; private set; }

        public WatchState State { get; set; }

        public int Tries { get; set; }

        public IDisposable? Retry { get; set; }

        public bool Owed { get; set; }

        public void Attach(IFolderWatcher watcher, int plan)
        {
            Watcher = watcher;
            Volatile.Write(ref _plan, plan);
            State = WatchState.Running;
        }

        public void Detach()
        {
            Volatile.Write(ref _plan, -1);
            Watcher?.Dispose();
            Watcher = null;
        }

        public void Close()
        {
            Detach();
            Retry?.Dispose();
            Retry = null;
            _quiet?.Dispose();
            _quiet = null;
        }

        public void ClearOwed()
        {
            Owed = false;
            _again = false;
            _quiet?.Dispose();
            _quiet = null;
        }

        // An overflow while this child's rescan is owed costs one more rescan once the child is quiet.
        public void Again(IWorkLoop loop, Action send)
        {
            _again = true;
            _quiet?.Dispose();
            _quiet = loop.After(RescanPolicy.OverflowQuiet, () =>
            {
                _quiet = null;
                if (_again && Watcher is not null)
                {
                    _again = false;
                    send();
                }
            });
        }

        // The watcher's own threads: only queue the event, tagged with the plan it belongs to.
        public void Created(string name)
        {
            var plan = Volatile.Read(ref _plan);
            if (plan >= 0)
            {
                path._loop.Post(() => path.OnCreated(this, plan, name));
            }
        }

        public void Deleted(string name)
        {
            var plan = Volatile.Read(ref _plan);
            if (plan >= 0)
            {
                path._loop.Post(() => path.OnDeleted(this, plan, name));
            }
        }

        public void Renamed(string? oldName, string? newName)
        {
            var plan = Volatile.Read(ref _plan);
            if (plan >= 0)
            {
                path._loop.Post(() => path.OnRenamed(this, plan, oldName, newName));
            }
        }

        public void Overflow()
        {
            var plan = Volatile.Read(ref _plan);
            if (plan >= 0)
            {
                path._loop.Post(() => path.OnOverflow(this, plan));
            }
        }

        public void Failed(int error)
        {
            var plan = Volatile.Read(ref _plan);
            if (plan >= 0)
            {
                path._loop.Post(() => path.OnFailed(this, plan, error));
            }
        }
    }
}
