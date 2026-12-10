namespace Flash.Kit.Files;

/// <summary>A session change the app is told about.</summary>
public enum SessionChange
{
    /// <summary>The session was locked.</summary>
    Lock,
    /// <summary>The session was unlocked.</summary>
    Unlock,
    /// <summary>The session was connected to the console (a user switch back).</summary>
    ConsoleConnect,
    /// <summary>The session was connected remotely.</summary>
    RemoteConnect,
}

/// <summary>
/// What waking and session changes cost the watch path. Nothing says whether a watch survives sleep or
/// hibernation, and no test may sleep the PC to find out, so every resume recreates the watches that
/// stopped and then asks for one full scan. A lock, an unlock or a reconnect does nothing: the watches
/// run while the session is away and cost nothing while nothing changes.
/// </summary>
public static class WakePolicy
{
    /// <summary>Whether a session change makes the watch path do anything (never).</summary>
    public static bool Acts(SessionChange change)
    {
        _ = change;
        return false;
    }

    /// <summary>Whether the resume scan waits for a root on this kind of volume to answer first: a scan
    /// that runs while such a root is still away lists nothing there and empties it.</summary>
    public static bool WaitsFor(VolumeKind kind) => kind is VolumeKind.Removable or VolumeKind.Network;
}
