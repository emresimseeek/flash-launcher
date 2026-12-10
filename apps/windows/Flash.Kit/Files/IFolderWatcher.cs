namespace Flash.Kit.Files;

/// <summary>One running watch on one folder. Its events reach the <see cref="IWatchEvents"/> it was
/// started with, on any thread; nothing reaches it after <see cref="IDisposable.Dispose"/> returns.</summary>
public interface IFolderWatcher : IDisposable
{
    /// <summary>The kernel buffer in bytes. Setting a new size restarts the watch, so events between
    /// the old handle's close and the new one's first read are lost.</summary>
    int BufferBytes { get; set; }
}

/// <summary>What one watch reports. Names are relative to the watched folder, as the OS gives them.</summary>
public interface IWatchEvents
{
    /// <summary>A file or folder appeared.</summary>
    void Created(string name);

    /// <summary>A file or folder is gone.</summary>
    void Deleted(string name);

    /// <summary>A rename; a half whose other half never came has that side null.</summary>
    void Renamed(string? oldName, string? newName);

    /// <summary>The buffer overflowed and its records were discarded; the watch keeps running.</summary>
    void Overflow();

    /// <summary>A completion error stopped the watch; <paramref name="error"/> is the OS error number.</summary>
    void Failed(int error);
}
