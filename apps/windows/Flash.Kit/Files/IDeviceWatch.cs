namespace Flash.Kit.Files;

/// <summary>What the system says about the device under a removable root.</summary>
public interface IDeviceEvents
{
    /// <summary>The device is about to be removed: every handle on it must close before this returns,
    /// or the eject is refused.</summary>
    void QueryRemove();

    /// <summary>The removal was cancelled; the device stays.</summary>
    void QueryRemoveFailed();

    /// <summary>The device is gone.</summary>
    void RemoveComplete();
}

/// <summary>Device-removal notifications for removable roots: a handle of its own on the root is
/// registered, so the system asks before it removes the device and the watches can let go of it.</summary>
public interface IDeviceWatch
{
    /// <summary>Registers the root's device; null when it cannot be registered. Disposing the result
    /// unregisters it and closes its handle.</summary>
    IDisposable? Register(string root, IDeviceEvents events);
}
