using System.Runtime.InteropServices;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Lifecycle state of account sync.</summary>
public enum SyncState : uint
{
    /// <summary>Sync is off.</summary>
    Off = 0,
    /// <summary>Sync is enabled and idle.</summary>
    Idle = 1,
    /// <summary>A sync cycle is in progress.</summary>
    Syncing = 2,
    /// <summary>Sync is paused due to a recoverable condition.</summary>
    Paused = 3,
    /// <summary>The last sync attempt failed.</summary>
    Error = 4,
}

/// <summary>Why sync is paused, stopped, or errored.</summary>
public enum SyncReason : uint
{
    /// <summary>No error or pause reason.</summary>
    None = 0,
    /// <summary>Network is unreachable.</summary>
    Offline = 1,
    /// <summary>Proxy refused the connection.</summary>
    Proxy = 2,
    /// <summary>System uses automatic proxy configuration (PAC/WPAD).</summary>
    ProxyAutoUnsupported = 3,
    /// <summary>Server TLS certificate was not trusted.</summary>
    Tls = 4,
    /// <summary>Server returned an error.</summary>
    Server = 5,
    /// <summary>Server rate-limited sync requests.</summary>
    RateLimited = 6,
    /// <summary>Account sync storage quota is full.</summary>
    StorageFull = 7,
    /// <summary>Synced data was erased from another device.</summary>
    GenerationChanged = 8,
    /// <summary>Signed in to a different account.</summary>
    AccountSwitched = 9,
    /// <summary>Session ended on the server.</summary>
    SessionEnded = 10,
    /// <summary>Host secret store error.</summary>
    SecretStore = 11,
    /// <summary>Synced data was erased from this device.</summary>
    Erased = 12,
    /// <summary>Client-side E2EE Recovery Key is missing or mismatched on this device.</summary>
    E2eeKeyMissing = 13,
}

/// <summary>Bitmask of sync flags (<c>FLASH_SYNC_FLAG_*</c>).</summary>
[Flags]
public enum SyncFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Sync is enabled.</summary>
    Enabled = NativeMethods.FLASH_SYNC_FLAG_ENABLED,
    /// <summary>Settings category is enabled.</summary>
    Settings = NativeMethods.FLASH_SYNC_FLAG_SETTINGS,
    /// <summary>Snippets category is enabled.</summary>
    Snippets = NativeMethods.FLASH_SYNC_FLAG_SNIPPETS,
    /// <summary>Quicklinks category is enabled.</summary>
    Quicklinks = NativeMethods.FLASH_SYNC_FLAG_QUICKLINKS,
    /// <summary>Plugins category is enabled.</summary>
    Plugins = NativeMethods.FLASH_SYNC_FLAG_PLUGINS,
    /// <summary>Conflict list has been fetched into RAM.</summary>
    ConflictsLoaded = NativeMethods.FLASH_SYNC_FLAG_CONFLICTS_LOADED,
    /// <summary>Opt-in client-side E2EE is enabled for Cloud Sync.</summary>
    E2ee = NativeMethods.FLASH_SYNC_FLAG_E2EE,
}

/// <summary>Explicit sync request passed to <see cref="Core.RequestSync"/>.</summary>
public enum SyncRequest : uint
{
    /// <summary>Pull if stale after launcher show.</summary>
    Shown = 1,
    /// <summary>Run a full sync cycle now.</summary>
    Now = 2,
    /// <summary>Fetch retained conflicts into RAM.</summary>
    Conflicts = 3,
    /// <summary>Erase all synced data on the server.</summary>
    Erase = 4,
}

/// <summary>Action on one conflict copy passed to <see cref="Core.ResolveSyncConflict"/>.</summary>
public enum SyncConflictAction : uint
{
    /// <summary>Restore the conflicting copy as the current item.</summary>
    Restore = 1,
    /// <summary>Delete the conflicting copy.</summary>
    Delete = 2,
}

/// <summary>Category of a conflicting sync item.</summary>
public enum SyncItemKind : uint
{
    /// <summary>Unknown item kind.</summary>
    Unknown = 0,
    /// <summary>A core setting.</summary>
    Setting = 1,
    /// <summary>Per-plugin settings.</summary>
    PluginSettings = 2,
    /// <summary>A snippet.</summary>
    Snippet = 3,
    /// <summary>A quicklink.</summary>
    Quicklink = 4,
    /// <summary>A plugin entry.</summary>
    Plugin = 5,
    /// <summary>A first-party local Markdown note.</summary>
    Note = 6,
    /// <summary>A first-party local Flash task.</summary>
    Task = 7,
}

/// <summary>Event raised when sync status, counts, or conflicts change.</summary>
public sealed record SyncChangedEvent() : FlashEvent;

/// <summary>Snapshot of account sync returned by <see cref="Core.Sync"/>.</summary>
public sealed record SyncRecord(
    SyncState State,
    SyncReason Reason,
    SyncFlags Flags,
    int HostStatus,
    long LastSyncedAt,
    uint ItemsUsed,
    uint ItemsLimit,
    ulong BytesUsed,
    ulong BytesLimit,
    uint ConflictsCount,
    uint TooLargeCount,
    uint HeldCount,
    uint OfferedCount,
    uint PendingCount)
{
    internal static SyncRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset)
    {
        var rawState = MemoryMarshal.Read<uint>(record[0..]);
        var rawReason = MemoryMarshal.Read<uint>(record[4..]);
        var state = Enum.IsDefined((SyncState)rawState) ? (SyncState)rawState : SyncState.Off;
        var reason = Enum.IsDefined((SyncReason)rawReason) ? (SyncReason)rawReason : SyncReason.Server;
        return new SyncRecord(
            State: state,
            Reason: reason,
            Flags: (SyncFlags)MemoryMarshal.Read<uint>(record[8..]),
            HostStatus: MemoryMarshal.Read<int>(record[12..]),
            LastSyncedAt: MemoryMarshal.Read<long>(record[16..]),
            ItemsUsed: MemoryMarshal.Read<uint>(record[24..]),
            ItemsLimit: MemoryMarshal.Read<uint>(record[28..]),
            BytesUsed: MemoryMarshal.Read<ulong>(record[32..]),
            BytesLimit: MemoryMarshal.Read<ulong>(record[40..]),
            ConflictsCount: MemoryMarshal.Read<uint>(record[48..]),
            TooLargeCount: MemoryMarshal.Read<uint>(record[52..]),
            HeldCount: MemoryMarshal.Read<uint>(record[56..]),
            OfferedCount: MemoryMarshal.Read<uint>(record[60..]),
            PendingCount: MemoryMarshal.Read<uint>(record[64..]));
    }
}

/// <summary>One retained conflict copy returned by <see cref="Core.SyncConflicts"/>.</summary>
public sealed record SyncConflictRecord(
    long Id,
    long ChangedAt,
    long LostAt,
    long KeptUntil,
    SyncItemKind Kind,
    bool IsCurrentDeleted,
    string ItemKey,
    string Title,
    string Preview)
{
    internal static SyncConflictRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset)
    {
        var rawKind = MemoryMarshal.Read<uint>(record[32..]);
        var kind = Enum.IsDefined((SyncItemKind)rawKind) ? (SyncItemKind)rawKind : SyncItemKind.Unknown;
        var flags = MemoryMarshal.Read<uint>(record[36..]);
        return new SyncConflictRecord(
            Id: MemoryMarshal.Read<long>(record[0..]),
            ChangedAt: MemoryMarshal.Read<long>(record[8..]),
            LostAt: MemoryMarshal.Read<long>(record[16..]),
            KeptUntil: MemoryMarshal.Read<long>(record[24..]),
            Kind: kind,
            IsCurrentDeleted: (flags & NativeMethods.FLASH_SYNC_CONFLICT_FLAG_CURRENT_DELETED) != 0,
            ItemKey: ListBlock.Text(record, 40, block, textOffset),
            Title: ListBlock.Text(record, 48, block, textOffset),
            Preview: ListBlock.Text(record, 56, block, textOffset));
    }
}

public sealed partial class Core
{
    /// <summary>Lock-free read of the current sync status record.</summary>
    public unsafe SyncRecord Sync()
    {
        using var lease = Acquire();
        FlashListHeader* list = null;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_sync_get(lease.Raw, &list, &error), error);
        var items = ListBlock.Read(list, FlashListKind.Sync, sizeof(FlashSyncRecord), SyncRecord.FromNative);
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, "sync list block did not contain 1 record", "");
        }
        return items[0];
    }

    /// <summary>Lock-free read of the RAM-only sync conflict list.</summary>
    public unsafe IReadOnlyList<SyncConflictRecord> SyncConflicts()
    {
        using var lease = Acquire();
        FlashListHeader* list = null;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_sync_conflicts(lease.Raw, &list, &error), error);
        return ListBlock.Read(
            list,
            FlashListKind.SyncConflicts,
            sizeof(FlashSyncConflictRecord),
            SyncConflictRecord.FromNative);
    }

    /// <summary>Queues a sync request (<see cref="SyncRequest"/>). Non-blocking.</summary>
    public unsafe void RequestSync(SyncRequest request)
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_sync_request(lease.Raw, (uint)request, &error), error);
    }

    /// <summary>Queues restoring or deleting one conflict copy. Non-blocking.</summary>
    public unsafe void ResolveSyncConflict(long conflictId, SyncConflictAction action)
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(
            NativeMethods.flash_sync_resolve_conflict(lease.Raw, conflictId, (uint)action, &error),
            error);
    }
}
