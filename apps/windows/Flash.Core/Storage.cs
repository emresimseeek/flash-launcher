using Flash.Core.Native;

namespace Flash.Core;

public sealed partial class Core
{
    /// <summary>Returns once every pick queued before the call is on disk, waiting at most
    /// <paramref name="timeout"/> (1 ms to 60 s; anything else is InvalidArgument, expiry is Timeout).
    /// Queued file changes and scans are waited for first, so a flush during a long scan can time out.</summary>
    public unsafe void Flush(TimeSpan timeout)
    {
        var ms = timeout.TotalMilliseconds;
        // Out-of-range values are passed as 0, which the core refuses with InvalidArgument.
        var clamped = ms is < 0 or > uint.MaxValue ? 0u : (uint)ms;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_core_flush(lease.Raw, clamped, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Deletes every learned ranking row (picks and frecency) and the list of recent searches;
    /// clipboard history, quicklinks and settings stay. Returns once the delete is on disk; on failure nothing changed.</summary>
    public unsafe void ClearLearnedHistory()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_ranking_clear(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Recent root search queries that ended in an activation, newest first (at most 20). RAM only.</summary>
    public unsafe IReadOnlyList<string> QueryHistory()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_query_history(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.QueryHistory,
            sizeof(FlashQueryRecord),
            static (record, bytes, textOffset) => ListBlock.Text(record, 0, bytes, textOffset));
    }

    /// <summary>Drops the learned frecency stamp and every query pick of <paramref name="itemKey"/> in RAM
    /// immediately and queues the disk deletes on the writer thread.</summary>
    public unsafe void ForgetRanking(string itemKey) =>
        Call(itemKey, static (c, a, al, e) => NativeMethods.flash_ranking_forget((Native.FlashCore*)c, a, al, e));
}
