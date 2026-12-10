using System.ComponentModel;
using System.Runtime.InteropServices;
using Flash.Kit.Files;

namespace Flash.App.Platform;

/// <summary>
/// The shared framework's file system watcher behind the watch path's factory: names only (files and
/// folders), raised on thread-pool threads, which only hand each event on. Uses nothing of the app's
/// own, so a probe can compile it unchanged.
/// </summary>
internal sealed partial class FolderWatchers : IFolderWatcherFactory
{
    public IFolderWatcher? Start(string folder, bool recursive, int bufferBytes, IWatchEvents events, out int error)
    {
        error = 0;
        FileSystemWatcher? watcher = null;
        try
        {
            watcher = new FileSystemWatcher(folder)
            {
                IncludeSubdirectories = recursive,
                NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName,
                InternalBufferSize = bufferBytes,
            };
            var watch = new Watch(watcher, events);
            watcher.EnableRaisingEvents = true;
            return watch;
        }
        catch (Exception e) when (e is IOException or ArgumentException or UnauthorizedAccessException or OutOfMemoryException or Win32Exception)
        {
            // Read before the dispose, which may make calls of its own.
            error = ErrorOf(e);
            watcher?.Dispose();
            return null;
        }
    }

    // The framework throws without the OS error number when the folder cannot be opened, so it is read
    // back from the open it just made on this thread; a missing folder fails in the constructor's own
    // check, which is "path not found".
    private static int ErrorOf(Exception e)
    {
        if (e is Win32Exception w)
        {
            return w.NativeErrorCode;
        }
        if (e is ArgumentException)
        {
            return 3;
        }
        var last = Marshal.GetLastPInvokeError();
        return last != 0 ? last : e.HResult & 0xFFFF;
    }

    private sealed partial class Watch : IFolderWatcher
    {
        private readonly FileSystemWatcher _watcher;
        private readonly IWatchEvents _events;
        private volatile bool _disposed;

        public Watch(FileSystemWatcher watcher, IWatchEvents events)
        {
            _watcher = watcher;
            _events = events;
            watcher.Created += (_, e) =>
            {
                if (!_disposed && e.Name is { } name)
                {
                    _events.Created(name);
                }
            };
            watcher.Deleted += (_, e) =>
            {
                if (!_disposed && e.Name is { } name)
                {
                    _events.Deleted(name);
                }
            };
            // A half without its pair has that name null; the full paths are never read, since a missing
            // half reads there as the watched folder itself.
            watcher.Renamed += (_, e) =>
            {
                if (!_disposed)
                {
                    _events.Renamed(e.OldName, e.Name);
                }
            };
            watcher.Error += (_, e) =>
            {
                if (_disposed)
                {
                    return;
                }
                switch (e.GetException())
                {
                    case InternalBufferOverflowException:
                        _events.Overflow();
                        break;
                    case Win32Exception w:
                        _events.Failed(w.NativeErrorCode);
                        break;
                    case var other:
                        _events.Failed(other.HResult & 0xFFFF);
                        break;
                }
            };
        }

        public int BufferBytes
        {
            get => _watcher.InternalBufferSize;
            set => _watcher.InternalBufferSize = value;
        }

        public void Dispose()
        {
            _disposed = true;
            _watcher.EnableRaisingEvents = false;
            _watcher.Dispose();
        }
    }
}
