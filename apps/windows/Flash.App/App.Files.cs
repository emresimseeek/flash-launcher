using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Files;
using Flash.Kit.Support;
using Windows.Win32.Foundation;

namespace Flash.App;

public partial class App
{
    private FileIndexController? _files;
    private FolderWatchPath? _watchPath;
    private WorkLoop? _filesLoop;
    private DeviceNotifications? _devices;
    private string _filesFields = "";

    // File search runs unless the timing switch turns it off, or a test launch would index anything
    // outside its scratch folder: then nothing watches or scans, and the ready line says why the run
    // must not go on. The fields are written before anything can scan.
    private void StartFiles()
    {
        var configured = ReadSetting("files.roots") is { } fragment ? Flash.Kit.Settings.Toml.StringArray(fragment) : null;
        var roots = configured is null ? null : EffectiveRoots.Resolve(configured, FilesHome());
        var scratch = Program.Switches.IsTestLaunch && Program.Switches.DataDir is { } data ? Path.GetDirectoryName(Path.GetFullPath(data)) : null;
        var safe = !Program.Switches.IsTestLaunch || (roots is not null && FilesReady.InScratch(roots, scratch));
        var on = _core is not null && _owner is not null && !Program.Switches.FilesOff && safe;
        _filesFields = FilesReady.Fields(on, roots, scratch, on ? "watch" : "none");
        if (!safe)
        {
            AppLog.Warn("files off: the test launch's roots are not all in its scratch folder");
        }
        if (!on)
        {
            return;
        }
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _filesLoop = new WorkLoop("files", type => AppLog.Error($"files work failed type={type}"));
        _devices = new DeviceNotifications(_owner!.Handle, queue, () => _watchPath?.OnVolumeArrival());
        FileIndexController? controller = null;
        _watchPath = new FolderWatchPath(_filesLoop, new FolderWatchers(), new VolumeInfo(), new LongNames(), new[] { _paths.Data, _paths.Cache },
            batch => controller?.Deliver(batch) ?? 0, FilesTiming, counts => _filesStatus.OnWatch(counts.Watching, counts.Unwatched, counts.Unreachable),
            work =>
            {
                if (!queue.TryEnqueue(() => work()))
                {
                    AppLog.Warn("files result dropped: the app is quitting");
                }
            }, _devices);
        if (_timing.IsOn)
        {
            // A batch has no progress of its own, so in timing mode the index's count is read a moment
            // after each window, when the core has applied it.
            var core = new CoreClient(_core!);
            var loop = _filesLoop;
            _watchPath.Funnel.Sent += () => _ = loop.After(TimeSpan.FromMilliseconds(500), () =>
            {
                var status = core.GetIndexStatus();
                FilesTiming($"files index state={(uint)status.State} entries={status.Entries} t={System.Diagnostics.Stopwatch.GetTimestamp()}");
            });
        }
        if (Program.Switches.ProbeFilesBuffer > 0)
        {
            _watchPath.StartBuffer = Program.Switches.ProbeFilesBuffer;
        }
        controller = new FileIndexController(new CoreClient(_core!), _watchPath, _watchPath.Funnel, _filesStatus, FilesHome, FilesTiming);
        _files = controller;
        controller.Start();
    }

    private void FilesTiming(string line)
    {
        if (_timing.IsOn)
        {
            // The scan starts before any outside reader can see the process, so the memory a scan
            // costs is measured from the app's own reading at the request.
            _timing.Line(line.StartsWith("files scan ", StringComparison.Ordinal) ? $"{line} private={OwnMemory.PrivateUsage()}" : line);
        }
    }

    // The watches, then the funnel's last batch, then the loop: the core is freed after this.
    private void StopFiles()
    {
        _files?.Stop();
        if (_filesLoop is not null && !_filesLoop.Stop(TimeSpan.FromSeconds(1)))
        {
            AppLog.Warn("files loop did not end in time");
        }
        _devices?.ReleaseAll();
    }

    private void OnIndexProgress(IndexStatus status)
    {
        if (_files is { } files)
        {
            files.OnProgress(status);
        }
        else
        {
            _filesStatus.OnProgress(status);
        }
    }

    private void OnIndexError(FlashException error) => _ = _files?.OnError(error) ?? _filesStatus.OnError(error);

    LRESULT? Shell.IOwnerEvents.OnDeviceChange(WPARAM wParam, LPARAM lParam) => _devices?.OnDeviceChange(wParam, lParam);
}
