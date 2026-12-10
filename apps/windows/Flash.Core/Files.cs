using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>What one change from the OS says; same numbers as <c>FlashFileChangeKind</c>.</summary>
public enum FileChangeKind : byte
{
    /// <summary>A file or folder appeared.</summary>
    Created = 1,
    /// <summary>A file or folder is gone.</summary>
    Removed = 2,
    /// <summary>The old path became the new one.</summary>
    Renamed = 3,
    /// <summary>The folder's contents may have changed in any way; the core walks it again.</summary>
    RescanDirectory = 4,
    /// <summary>Events were lost; the core scans every root again.</summary>
    RescanAll = 5,
}

/// <summary>One file change as ReadDirectoryChangesW reported it. Paths are absolute; <paramref name="OldPath"/>
/// is set for <see cref="FileChangeKind.Renamed"/> only, and both are empty for <see cref="FileChangeKind.RescanAll"/>.</summary>
public readonly record struct FileChange(FileChangeKind Kind, bool IsDirectory, string Path, string OldPath);

/// <summary>Where the file index is; same numbers as <c>FlashIndexState</c>.</summary>
public enum IndexState : uint
{
    /// <summary>The core has not opened the index yet.</summary>
    Loading = 0,
    /// <summary>No index yet, or a damaged one was deleted: call <see cref="Core.ScanFiles"/>.</summary>
    Empty = 1,
    /// <summary>A scan runs; searches use the previous index meanwhile.</summary>
    Scanning = 2,
    /// <summary>The index is ready.</summary>
    Ready = 3,
}

/// <summary>The file index's state and counts, copied out of the core.</summary>
/// <param name="State">Where the index is.</param>
/// <param name="Cursor">The OS position of the last applied batch (0 = none); resume the stream there.</param>
/// <param name="Entries">Live files and folders.</param>
/// <param name="Scanned">Entries the running scan has recorded; 0 when no scan runs.</param>
/// <param name="Skipped">Names and changes skipped since the core started.</param>
/// <param name="IsStale">The index was built with other <c>[files]</c> settings: scan again.</param>
/// <param name="WasDiscarded">A damaged index, or one in another format, was deleted at start.</param>
/// <param name="IsTruncated">The last scan stopped at the entry cap.</param>
/// <param name="IsUnreachable">A root cannot be reached (its volume is absent): its entries are kept and hidden, and
/// <see cref="Core.GetIndexRoots"/> says which.</param>
public readonly record struct IndexStatus(
    IndexState State,
    ulong Cursor,
    ulong Entries,
    ulong Scanned,
    ulong Skipped,
    bool IsStale,
    bool WasDiscarded,
    bool IsTruncated,
    bool IsUnreachable = false)
{
    internal static IndexStatus Copy(in FlashIndexStatus raw) => new(
        (IndexState)raw.state,
        raw.cursor,
        raw.entries,
        raw.scanned,
        raw.skipped,
        (raw.flags & NativeMethods.FLASH_INDEX_FLAG_STALE) != 0,
        (raw.flags & NativeMethods.FLASH_INDEX_FLAG_DISCARDED) != 0,
        (raw.flags & NativeMethods.FLASH_INDEX_FLAG_TRUNCATED) != 0,
        (raw.flags & NativeMethods.FLASH_INDEX_FLAG_UNREACHABLE) != 0);
}

/// <summary>What the core knows of one <c>[files]</c> root; same numbers as <c>FlashIndexRootState</c>. A value a
/// newer core adds reads as the number it has.</summary>
public enum IndexRootState : uint
{
    /// <summary>No scan or root rescan has looked at it yet.</summary>
    Unread = 0,
    /// <summary>The last look read it.</summary>
    Read = 1,
    /// <summary>Its volume is absent: its entries are kept, hidden, for up to 30 days.</summary>
    Unreachable = 2,
    /// <summary>Nothing is there on a mounted volume.</summary>
    Missing = 3,
    /// <summary>At or below a blocked path.</summary>
    Blocked = 4,
    /// <summary>Unreachable for 30 days: its entries were dropped until it returns.</summary>
    Expired = 5,
}

/// <summary>One root as the core spells it (the prefix change paths must start with), with its state.</summary>
public readonly record struct IndexRoot(string Path, IndexRootState State);

/// <summary>The file index's state or scan counts changed: after start, while a scan runs, at its end
/// and when the index goes stale.</summary>
public sealed record IndexProgressEvent(IndexStatus Status) : FlashEvent;

/// <summary>How hard the file index works; same numbers as the native <c>FlashIndexPriority</c>.</summary>
public enum IndexPriority : uint
{
    /// <summary>The default: the walk's usual threads.</summary>
    Normal = 0,
    /// <summary>One walking thread, for battery saver or a hot machine.</summary>
    Low = 1,
}

public sealed partial class Core
{
    /// <summary>Starts a walk of the folders in <c>[files] roots</c> and returns at once. Progress arrives as
    /// <see cref="IndexProgressEvent"/>s; the last one has state <see cref="IndexState.Ready"/>. The core never
    /// scans on its own: call this when the index is empty or stale, or after the user changes <c>[files]</c>.</summary>
    public unsafe void ScanFiles()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_index_scan(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Hands the core one batch of file changes and returns at once; <paramref name="cursor"/> is the
    /// USN after this batch (0 = none). Returns how many changes were skipped because a path cannot be UTF-8:
    /// a Windows name may hold a lone UTF-16 surrogate, and such a path is sent as invalid bytes, so the core
    /// skips and counts it instead of indexing a repaired name that matches no file.</summary>
    public unsafe int FilesChanged(ReadOnlySpan<FileChange> changes, ulong cursor)
    {
        // Every path in one buffer and every record in one array, so one call pins two allocations.
        var size = 0;
        foreach (var c in changes)
        {
            size += ByteCount(c.Path) + ByteCount(c.OldPath);
        }
        var text = new byte[size];
        var records = new Native.FlashFileChange[changes.Length];
        var at = 0;
        FlashTextRef Ref(string? s)
        {
            var start = at;
            if (s is not null && HasLoneSurrogate(s))
            {
                text[at++] = NotUtf8;
            }
            else
            {
                at += Encoding.UTF8.GetBytes(s ?? "", text.AsSpan(at));
            }
            return new FlashTextRef { offset = (uint)start, len = (uint)(at - start) };
        }
        for (var i = 0; i < changes.Length; i++)
        {
            records[i] = new Native.FlashFileChange
            {
                kind = (byte)changes[i].Kind,
                is_dir = changes[i].IsDirectory ? (byte)1 : (byte)0,
                reserved = 0,
                path = Ref(changes[i].Path),
                old_path = Ref(changes[i].OldPath),
            };
        }
        FlashError* error = null;
        FlashStatus status;
        uint skipped = 0;
        fixed (byte* t = text)
        fixed (Native.FlashFileChange* r = records)
        {
            var batch = new FlashFileBatch
            {
                struct_size = (uint)sizeof(FlashFileBatch),
                record_size = (uint)sizeof(Native.FlashFileChange),
                records = r,
                count = (nuint)records.Length,
                text = t,
                text_len = (nuint)text.Length,
                cursor = cursor,
            };
            using var lease = Acquire();
            status = NativeMethods.flash_files_changed(lease.Raw, &batch, &skipped, &error);
        }
        FlashException.Check(status, error);
        return (int)skipped;
    }

    // 0xFF never occurs in UTF-8, so the core's own check refuses the path; Encoding.UTF8 would instead
    // replace the surrogate with U+FFFD and hand over a valid path that names a different file.
    private const byte NotUtf8 = 0xFF;

    private static int ByteCount(string? s) =>
        s is null ? 0 : HasLoneSurrogate(s) ? 1 : Encoding.UTF8.GetByteCount(s);

    private static bool HasLoneSurrogate(string s)
    {
        for (var i = 0; i < s.Length; i++)
        {
            if (char.IsHighSurrogate(s[i]) && i + 1 < s.Length && char.IsLowSurrogate(s[i + 1]))
            {
                i++;
            }
            else if (char.IsSurrogate(s[i]))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>Sets the folders the app cannot read without a system prompt. A scan lists such a folder but
    /// never opens anything at or below it, a change there is skipped before the disk is touched, and entries
    /// already indexed below it go. The list replaces the previous one and is not saved: set it after every
    /// start, before the first scan or change batch. Each path must be absolute with no empty, <c>.</c> or
    /// <c>..</c> component; at most 64 of them.</summary>
    public unsafe void SetBlockedPaths(IReadOnlyList<string> paths)
    {
        WithPathList(paths, static (raw, list, err) => NativeMethods.flash_files_set_blocked((Native.FlashCore*)raw, list, err));
    }

    /// <summary>Supplies app-read project paths for <paramref name="source"/> (ordered most recent first).</summary>
    public unsafe void ProjectsSupply(ProjectSource source, IReadOnlyList<string> paths)
    {
        var rawSource = (uint)source;
        WithPathList(paths, (raw, list, err) => NativeMethods.flash_projects_supply(raw, rawSource, list, err));
    }

    private unsafe delegate FlashStatus PathListCall(Native.FlashCore* raw, FlashPathList* list, FlashError** error);

    private unsafe void WithPathList(IReadOnlyList<string> paths, PathListCall call)
    {
        ArgumentNullException.ThrowIfNull(paths);
        // One buffer for every path and one ref array, as FilesChanged packs its batch.
        var size = 0;
        foreach (var p in paths)
        {
            size += Encoding.UTF8.GetByteCount(p);
        }
        var text = new byte[size];
        var refs = new FlashTextRef[paths.Count];
        var at = 0;
        for (var i = 0; i < paths.Count; i++)
        {
            var start = at;
            at += Encoding.UTF8.GetBytes(paths[i], text.AsSpan(at));
            refs[i] = new FlashTextRef { offset = (uint)start, len = (uint)(at - start) };
        }
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* t = text)
        fixed (FlashTextRef* r = refs)
        {
            var list = new FlashPathList
            {
                struct_size = (uint)sizeof(FlashPathList),
                reserved = 0,
                paths = r,
                count = (nuint)refs.Length,
                text = t,
                text_len = (nuint)text.Length,
            };
            using var lease = Acquire();
            status = call(lease.Raw, &list, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Sets how hard scans and the indexer work; a running scan takes it at its next folder. On
    /// Windows only the number of walking threads follows it.</summary>
    public unsafe void SetIndexPriority(IndexPriority priority)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_index_set_priority(lease.Raw, (uint)priority, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every root <c>[files] roots</c> expands to, in config order and the core's spelling, with its state.
    /// Reads the core's memory only, so it is cheap and may run on any thread. Read it at start and again on
    /// SETTINGS_CHANGED("files") instead of expanding the roots in the app.</summary>
    public unsafe IReadOnlyList<IndexRoot> GetIndexRoots()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_index_roots(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Roots,
            sizeof(FlashIndexRootRecord),
            static (record, bytes, textOffset) => new IndexRoot(
                ListBlock.Text(record, 0, bytes, textOffset),
                (IndexRootState)System.Runtime.InteropServices.MemoryMarshal.Read<uint>(record[8..])));
    }

    /// <summary>The file index's state, counts, cursor and flags.</summary>
    public unsafe IndexStatus GetIndexStatus()
    {
        FlashIndexStatus raw;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_index_status(lease.Raw, &raw, (uint)sizeof(FlashIndexStatus), &error);
        }
        FlashException.Check(status, error);
        return IndexStatus.Copy(raw);
    }
}
