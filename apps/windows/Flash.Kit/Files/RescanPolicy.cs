using Flash.Core;

namespace Flash.Kit.Files;

/// <summary>
/// What a lost-events signal costs and when a stopped watch is tried again. A child's overflow or error
/// rescans that child; a root's own watch asks for a full scan, since a rescan of a root is a one-thread
/// walk inside a batch that no scan request cancels. A gone folder gets the cheap record that removes
/// it; an unreachable one gets nothing, so an unplugged drive never empties its rows.
/// </summary>
public static class RescanPolicy
{
    /// <summary>Tries of a stopped watch before it is left to start, wake and settings changes.</summary>
    public const int MaxTries = 8;

    /// <summary>The longest wait between two tries.</summary>
    public static readonly TimeSpan MaxDelay = TimeSpan.FromSeconds(60);

    /// <summary>How long a further overflow of a child whose rescan is owed must be quiet before that
    /// child is rescanned once more.</summary>
    public static readonly TimeSpan OverflowQuiet = TimeSpan.FromSeconds(1);

    /// <summary>How long a resume or a re-arm waits for removable and network roots before its scan.</summary>
    public static readonly TimeSpan RemovableWait = TimeSpan.FromSeconds(30);

    /// <summary>Whether a child's overflow rescans the child (true) or asks for a full scan.</summary>
    public static bool ChildOverflowRescansTheChild { get; set; } = true;

    /// <summary>The wait before try <paramref name="attempt"/> (1-based): 1, 2, 4 ... seconds, at most
    /// <see cref="MaxDelay"/>.</summary>
    public static TimeSpan Delay(int attempt)
    {
        var seconds = Math.Pow(2, Math.Clamp(attempt, 1, 30) - 1);
        return TimeSpan.FromSeconds(Math.Min(seconds, MaxDelay.TotalSeconds));
    }

    /// <summary>The buffer after an overflow at <paramref name="buffer"/>: raised once to the ceiling;
    /// a watch already there keeps it (a zero-byte completion at the ceiling may mean the buffer was
    /// too large to allocate, so raising again would not help).</summary>
    public static int RaisedBuffer(int buffer) => buffer < WatchPlan.MaxBuffer ? WatchPlan.MaxBuffer : buffer;

    /// <summary>The record that answers lost events on a running or recreated watch.</summary>
    public static FileChange LostEvents(WatchSpec watch) =>
        watch.IsRoot || !ChildOverflowRescansTheChild
            ? new FileChange(FileChangeKind.RescanAll, false, "", "")
            : new FileChange(FileChangeKind.RescanDirectory, true, watch.CorePath, "");

    /// <summary>The record for a watched folder found gone: a child is removed; a root is rescanned,
    /// which empties it in one cheap call.</summary>
    public static FileChange Gone(WatchSpec watch) =>
        watch.IsRoot
            ? new FileChange(FileChangeKind.RescanDirectory, true, watch.Root, "")
            : new FileChange(FileChangeKind.Removed, true, watch.CorePath, "");
}
