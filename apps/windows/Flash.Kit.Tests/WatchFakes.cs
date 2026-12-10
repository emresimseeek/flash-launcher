using System.Diagnostics;
using Flash.Core;
using Flash.Kit.Files;

namespace Flash.Kit.Tests;

/// <summary>A work loop the test drives: posted work runs on <see cref="Run"/>, timed work when the test
/// moves the clock past it.</summary>
internal sealed class ManualLoop : IWorkLoop
{
    private readonly Queue<Action> _queue = new();
    private readonly List<Timed> _timed = [];

    public long Now { get; private set; }

    public void Post(Action work) => _queue.Enqueue(work);

    public IDisposable After(TimeSpan delay, Action work)
    {
        var timed = new Timed(this, Now + Ticks(delay), work);
        _timed.Add(timed);
        return timed;
    }

    public int Pending => _timed.Count;

    public void Run()
    {
        while (_queue.TryDequeue(out var work))
        {
            work();
        }
    }

    public void Advance(TimeSpan by)
    {
        var target = Now + Ticks(by);
        Run();
        while (true)
        {
            var due = _timed.Where(t => t.Due <= target).OrderBy(t => t.Due).FirstOrDefault();
            if (due is null)
            {
                break;
            }
            _ = _timed.Remove(due);
            Now = Math.Max(Now, due.Due);
            due.Work();
            Run();
        }
        Now = target;
        Run();
    }

    private static long Ticks(TimeSpan span) => (long)(span.TotalSeconds * Stopwatch.Frequency);

    private sealed class Timed(ManualLoop loop, long due, Action work) : IDisposable
    {
        public long Due { get; } = due;

        public Action Work { get; } = work;

        public void Dispose() => loop._timed.Remove(this);
    }
}

internal sealed class FakeWatcher(FakeWatchers owner, string folder, bool recursive, int buffer, IWatchEvents events) : IFolderWatcher
{
    private int _buffer = buffer;

    public string Folder { get; } = folder;

    public bool Recursive { get; } = recursive;

    public IWatchEvents Events { get; } = events;

    public bool Disposed { get; private set; }

    public int BufferBytes
    {
        get => _buffer;
        set
        {
            _buffer = value;
            owner.Log.Add($"buffer {Folder} {value} waiting={owner.Waiting?.Invoke() ?? 0}");
        }
    }

    public void Dispose()
    {
        Disposed = true;
        owner.Log.Add($"dispose {Folder}");
    }
}

/// <summary>Watches that raise only what the test tells them to.</summary>
internal sealed class FakeWatchers(List<string> log) : IFolderWatcherFactory
{
    public List<string> Log { get; } = log;

    /// <summary>Records waiting in the funnel when a buffer is set.</summary>
    public Func<int>? Waiting { get; set; }

    public List<FakeWatcher> All { get; } = [];

    /// <summary>Folders that refuse a watch, with the error number they give.</summary>
    public Dictionary<string, int> Refuse { get; } = new(StringComparer.Ordinal);

    public IFolderWatcher? Start(string folder, bool recursive, int bufferBytes, IWatchEvents events, out int error)
    {
        if (Refuse.TryGetValue(folder, out error))
        {
            Log.Add($"refused {folder}");
            return null;
        }
        error = 0;
        var watcher = new FakeWatcher(this, folder, recursive, bufferBytes, events);
        All.Add(watcher);
        Log.Add($"start {folder}{(recursive ? " r" : "")}");
        return watcher;
    }

    /// <summary>The live watch on a folder.</summary>
    public FakeWatcher On(string folder) => All.Last(w => w.Folder == folder && !w.Disposed);

    public bool Watching(string folder) => All.Any(w => w.Folder == folder && !w.Disposed);
}

/// <summary>A file system of listings only; every call is recorded by its kind.</summary>
internal sealed class FakeFolders : IFolderSystem
{
    public Dictionary<string, List<FolderEntry>> Listings { get; } = new(StringComparer.OrdinalIgnoreCase);

    public Dictionary<string, Reach> Reaches { get; } = new(StringComparer.OrdinalIgnoreCase);

    public Dictionary<string, VolumeKind> Volumes { get; } = new(StringComparer.OrdinalIgnoreCase);

    public List<string> Calls { get; } = [];

    public static FolderEntry Dir(string name) => new(name, FolderEntry.DirectoryBit, 0);

    public IReadOnlyList<FolderEntry>? Folders(string folder, out int error)
    {
        Calls.Add("list");
        error = 0;
        if (Listings.TryGetValue(folder, out var list))
        {
            return list;
        }
        error = 5;
        return null;
    }

    public FolderEntry? Entry(string path)
    {
        Calls.Add("entry");
        var parent = FilePaths.Parent(path);
        var name = path[(path.LastIndexOf('\\') + 1)..];
        return parent is not null && Listings.TryGetValue(parent, out var list) && list.FirstOrDefault(e => e.Name == name) is { Name: not null } found
            ? found
            : null;
    }

    public Reach Reach(string folder)
    {
        Calls.Add("reach");
        return Reaches.GetValueOrDefault(folder, Files.Reach.Present);
    }

    public VolumeKind Volume(string folder)
    {
        Calls.Add("volume");
        return Volumes.GetValueOrDefault(folder, VolumeKind.Fixed);
    }
}

internal sealed class FakeLongNames : ILongNames
{
    public Dictionary<string, string> Long { get; } = new(StringComparer.OrdinalIgnoreCase);

    public List<string> Asked { get; } = [];

    public string? Expand(string path)
    {
        Asked.Add(path);
        return Long.GetValueOrDefault(path);
    }
}

internal sealed class FakeDevices : IDeviceWatch
{
    public Dictionary<string, IDeviceEvents> Registered { get; } = new(StringComparer.Ordinal);

    public IDisposable? Register(string root, IDeviceEvents events)
    {
        Registered[root] = events;
        return new Release(() => Registered.Remove(root));
    }

    private sealed class Release(Func<bool> release) : IDisposable
    {
        public void Dispose() => _ = release();
    }
}

/// <summary>The watch path over fakes, with a root C:\r holding the shapes the plan must tell apart.</summary>
internal sealed class WatchRig
{
    public const string Root = @"C:\r";

    public WatchRig(SkipRules? rules = null)
    {
        Rules = rules ?? new SkipRules(["node_modules", "AppData"], true);
        Watchers = new FakeWatchers(Log);
        Folders.Listings[Root] =
        [
            FakeFolders.Dir("a"),
            FakeFolders.Dir("b"),
            FakeFolders.Dir("node_modules"),
            FakeFolders.Dir("AppData"),
            FakeFolders.Dir(".git"),
            FakeFolders.Dir("Mac.app"),
            new FolderEntry("link", FolderEntry.DirectoryBit | FolderEntry.ReparsePointBit, 0xA0000003),
            new FolderEntry("cloud", FolderEntry.DirectoryBit | FolderEntry.ReparsePointBit, 0x9000001A),
            new FolderEntry("virt", FolderEntry.DirectoryBit | FolderEntry.RecallOnOpenBit, 0),
            new FolderEntry("file.txt", 0x20, 0),
        ];
        Path = new FolderWatchPath(Loop, Watchers, Folders, Names, [@"C:\flash\data", @"C:\flash\cache"], Deliver, Timing.Add, c => Counts = c, run => run(), Devices);
        Watchers.Waiting = () => Path.Funnel.Pending;
    }

    public ManualLoop Loop { get; } = new();

    public List<string> Log { get; } = [];

    public FakeWatchers Watchers { get; }

    public FakeFolders Folders { get; } = new();

    public FakeLongNames Names { get; } = new();

    public FakeDevices Devices { get; } = new();

    public List<string> Timing { get; } = [];

    public List<FileChange[]> Batches { get; } = [];

    public SkipRules Rules { get; set; }

    public FolderWatchPath Path { get; }

    public WatchCounts Counts { get; private set; }

    public bool Started { get; private set; }

    public IEnumerable<FileChange> Sent => Batches.SelectMany(b => b);

    public void Start(params string[] roots)
    {
        Path.Start(new RootSet(roots.Length == 0 ? [Root] : roots, 0, 0), Rules, () => Started = true);
        Loop.Run();
    }

    /// <summary>Closes the batch window.</summary>
    public void Window() => Loop.Advance(TimeSpan.FromMilliseconds(300));

    public FakeWatcher Child(string name) => Watchers.On(FilePaths.Join(Root, name));

    public FakeWatcher RootWatch => Watchers.On(Root);

    public void Status(IndexState state)
    {
        Path.OnIndexStatus(new IndexStatus(state, 0, 0, 0, 0, false, false, false));
        Loop.Run();
    }

    private int Deliver(IReadOnlyList<FileChange> batch)
    {
        Batches.Add([.. batch]);
        Log.Add($"send {batch.Count}");
        return 0;
    }
}
