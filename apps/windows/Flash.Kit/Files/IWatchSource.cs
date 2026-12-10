using Flash.Core;

namespace Flash.Kit.Files;

/// <summary>What follows changes below the roots: the watch plan of the app, or nothing.</summary>
public interface IWatchSource
{
    /// <summary>"watch", or "none" when nothing follows changes (the ready line's source field).</summary>
    string Name { get; }

    /// <summary>Starts watching, replacing any plan already running (its watches disposed first); calls
    /// <paramref name="started"/> once every root has started or failed.</summary>
    void Start(RootSet roots, SkipRules rules, Action started);

    /// <summary>Disposes every watch; nothing is delivered after it returns.</summary>
    void Stop();

    /// <summary>The core's status, as each progress reports it.</summary>
    void OnIndexStatus(IndexStatus status);

    /// <summary>The PC resumed from sleep or hibernation.</summary>
    void OnResume();

    /// <summary>The session was locked, unlocked or reconnected.</summary>
    void OnSessionChanged(SessionChange change);
}

/// <summary>The thread that batches records and hands each batch to <see cref="FileIndexController.Deliver"/>.</summary>
public interface IChangeFunnel
{
    /// <summary>Sends what is queued, then stops taking records; returns how many records were cut
    /// because <paramref name="limit"/> passed first.</summary>
    int DrainAndStop(TimeSpan limit);
}

/// <summary>Why a scan was asked for (the timing line's reason).</summary>
public enum ScanReason
{
    /// <summary>A start: the watch path has no history of what changed while Flash was closed.</summary>
    Start,
    /// <summary>The index was built with other settings, or a scan was owed.</summary>
    Stale,
    /// <summary>The [files] settings changed.</summary>
    Settings,
    /// <summary>A watcher lost events.</summary>
    Overflow,
    /// <summary>The PC woke.</summary>
    Resume,
    /// <summary>Rebuild on the Files page.</summary>
    User,
    /// <summary>There is no index.</summary>
    Empty,
}
