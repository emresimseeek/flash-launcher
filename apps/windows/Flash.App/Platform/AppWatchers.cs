using Flash.Kit.Apps;
using Flash.Kit.Files;
using Flash.Kit.Support;
using Windows.ApplicationModel;
using Windows.Win32;
using Windows.Win32.UI.Shell;

namespace Flash.App.Platform;

/// <summary>
/// The two change sources of the app list: package events for packaged apps, and the per-user and
/// all-users Start-menu folders for classic shortcuts. Both raise on threads of their own; the handler
/// only queues a rescan request, never touches the catalog.
/// </summary>
internal sealed class AppWatchers : IAppWatchers
{
    // The largest buffer the watcher takes; a burst beyond it overflows into a full rescan.
    private const int WatchBufferBytes = 64 * 1024;

    private readonly object _gate = new();
    private readonly List<Slot> _folders = [];
    private PackageCatalog? _catalog;
    private bool _stopped;

    public event Action<AppSignal>? Changed;

    /// <summary>The Start-menu roots, resolved through the known-folder API.</summary>
    public static unsafe IReadOnlyList<string> Roots()
    {
        var roots = new List<string>();
        foreach (var known in new[] { PInvoke.FOLDERID_Programs, PInvoke.FOLDERID_CommonPrograms })
        {
            var id = known;
            Windows.Win32.Foundation.PWSTR path = default;
            // The shell allocates the string; it is freed here whether or not the call worked.
            var hr = PInvoke.SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG.KF_FLAG_DEFAULT, Windows.Win32.Foundation.HANDLE.Null, &path);
            if (hr.Succeeded && path.Value is not null)
            {
                roots.Add(path.ToString());
            }
            PInvoke.CoTaskMemFree(path.Value);
        }
        return roots;
    }

    /// <summary>Per root, the newest last-write time of any folder under it (folders only), in ticks.</summary>
    public static IReadOnlyList<long> RootStamps()
    {
        var stamps = new List<long>();
        foreach (var root in Roots())
        {
            try
            {
                var newest = Directory.GetLastWriteTimeUtc(root).Ticks;
                foreach (var folder in Directory.EnumerateDirectories(root, "*", SearchOption.AllDirectories))
                {
                    newest = Math.Max(newest, Directory.GetLastWriteTimeUtc(folder).Ticks);
                }
                stamps.Add(newest);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                stamps.Add(0);
            }
        }
        return stamps;
    }

    public void Start()
    {
        lock (_gate)
        {
            _stopped = false;
            foreach (var root in Roots())
            {
                var slot = new Slot(root);
                slot.Retry = new WatchRetry(
                    (delay, work) => new Timer(_ => work(), null, delay, Timeout.InfiniteTimeSpan),
                    () => Open(slot),
                    () =>
                    {
                        AppLog.Info("start menu watcher recreated");
                        Changed?.Invoke(new AppSignal.Overflow());
                    });
                _ = Open(slot);
                _folders.Add(slot);
            }
        }
        try
        {
            _catalog = PackageCatalog.OpenForCurrentUser();
            _catalog.PackageInstalling += OnInstalling;
            _catalog.PackageUpdating += OnUpdating;
            _catalog.PackageUninstalling += OnUninstalling;
            _catalog.PackageStatusChanged += OnStatusChanged;
        }
        catch (Exception e) when (e is UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Warn($"package watcher not started hr=0x{e.HResult:X8}");
            _catalog = null;
        }
        AppLog.Info($"app watchers started folders={_folders.Count(f => f.Watcher is not null)} packages={(_catalog is null ? 0 : 1)}");
    }

    public void Stop()
    {
        lock (_gate)
        {
            _stopped = true;
            foreach (var slot in _folders)
            {
                slot.Retry?.Dispose();
                Close(slot);
            }
            _folders.Clear();
        }
        if (_catalog is { } catalog)
        {
            catalog.PackageInstalling -= OnInstalling;
            catalog.PackageUpdating -= OnUpdating;
            catalog.PackageUninstalling -= OnUninstalling;
            catalog.PackageStatusChanged -= OnStatusChanged;
            _catalog = null;
        }
    }

    private void OnFolderChange(object sender, FileSystemEventArgs e) => Changed?.Invoke(new AppSignal.Directory());

    // One try of a root's watch; on a retry the timer's thread runs it, so it takes the gate.
    private bool Open(Slot slot)
    {
        lock (_gate)
        {
            if (_stopped)
            {
                return true;
            }
            try
            {
                var watcher = new FileSystemWatcher(slot.Root)
                {
                    IncludeSubdirectories = true,
                    NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite,
                    InternalBufferSize = WatchBufferBytes,
                };
                watcher.Created += OnFolderChange;
                watcher.Deleted += OnFolderChange;
                watcher.Changed += OnFolderChange;
                watcher.Renamed += (_, _) => Changed?.Invoke(new AppSignal.Directory());
                watcher.Error += (_, e) => OnError(slot, watcher, e.GetException());
                watcher.EnableRaisingEvents = true;
                slot.Watcher = watcher;
                return true;
            }
            catch (Exception e) when (e is IOException or ArgumentException or UnauthorizedAccessException)
            {
                AppLog.Warn($"start menu watcher not started hr=0x{e.HResult:X8}");
                return false;
            }
        }
    }

    // An overflow keeps the watcher running; any other error has stopped it, so it is recreated by the
    // shared retry rule and the list is rescanned either way.
    private void OnError(Slot slot, FileSystemWatcher watcher, Exception error)
    {
        AppLog.Warn($"start menu watcher error hr=0x{error.HResult:X8}");
        Changed?.Invoke(new AppSignal.Overflow());
        if (error is InternalBufferOverflowException)
        {
            return;
        }
        lock (_gate)
        {
            if (_stopped || slot.Watcher != watcher)
            {
                return;
            }
            Close(slot);
            slot.Retry?.Failed();
        }
    }

    private static void Close(Slot slot)
    {
        if (slot.Watcher is { } watcher)
        {
            watcher.EnableRaisingEvents = false;
            watcher.Dispose();
            slot.Watcher = null;
        }
    }

    private sealed class Slot(string root)
    {
        public string Root { get; } = root;

        public FileSystemWatcher? Watcher { get; set; }

        public WatchRetry? Retry { get; set; }
    }

    // Only the family name is taken from an event: on this PC the event's version read 0.0.0.0 and its
    // install path was empty in an uninstall and in an update's source, so the family is looked up
    // again when it is read. A failed operation (ErrorCode) leaves whatever the family now is, and that
    // read finds it; Progress ran 0 to 100, not the documented 0 to 1, so it is never used.
    private void OnInstalling(PackageCatalog sender, PackageInstallingEventArgs e) => Package(e.Package, e.IsComplete);

    private void OnUpdating(PackageCatalog sender, PackageUpdatingEventArgs e) => Package(e.TargetPackage, e.IsComplete);

    private void OnUninstalling(PackageCatalog sender, PackageUninstallingEventArgs e) => Package(e.Package, e.IsComplete);

    // A status change has no progress, so it is complete when raised. It goes the per-family way like
    // the others: the read refuses a main package whose status is not OK, and that refusal falls back
    // to the full scan, so only a family the reader can answer exactly is patched.
    private void OnStatusChanged(PackageCatalog sender, PackageStatusChangedEventArgs e) => Package(e.Package, true);

    private void Package(Package? package, bool complete)
    {
        string family;
        try
        {
            family = package?.Id.FamilyName ?? "";
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or InvalidOperationException)
        {
            family = "";
        }
        Changed?.Invoke(new AppSignal.Package(family, complete));
    }
}
