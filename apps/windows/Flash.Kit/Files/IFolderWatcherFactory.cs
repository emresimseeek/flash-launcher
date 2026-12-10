namespace Flash.Kit.Files;

/// <summary>Starts watches; the app's is the shared framework's file system watcher, names only.</summary>
public interface IFolderWatcherFactory
{
    /// <summary>A watch on <paramref name="folder"/> (its subtree too when <paramref name="recursive"/>),
    /// already raising; or null with the OS error number in <paramref name="error"/>.</summary>
    IFolderWatcher? Start(string folder, bool recursive, int bufferBytes, IWatchEvents events, out int error);
}
