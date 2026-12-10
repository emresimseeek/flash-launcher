using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Kind of one line in a <see cref="Core.StoreDetail"/> list. Append-only.</summary>
public enum StoreLineKind : uint
{
    /// <summary>Entry title.</summary>
    Title = 0,
    /// <summary>Author, version, verified, or built-in subtitle.</summary>
    Byline = 1,
    /// <summary>Body paragraph.</summary>
    Paragraph = 2,
    /// <summary>Section heading.</summary>
    Heading = 3,
    /// <summary>Capability, permission, or finding item.</summary>
    Item = 4,
    /// <summary>Negative capability item (e.g. "No files or folders").</summary>
    ItemNone = 5,
    /// <summary>Secondary trust or informational note.</summary>
    Note = 6,
    /// <summary>Safety or compatibility warning.</summary>
    Warning = 7,
    /// <summary>Monospaced source code text.</summary>
    Code = 8,
}

/// <summary>One typed line returned by <see cref="Core.StoreDetail"/>.</summary>
/// <param name="Kind">Line role for layout.</param>
/// <param name="IsNew">True when this line marks a right added by a pending update.</param>
/// <param name="Text">UTF-8 line text.</param>
public sealed record StoreDetailLine(StoreLineKind Kind, bool IsNew, string Text);

/// <summary>Kind of a store safety or staleness notice. Append-only.</summary>
public enum StoreNoticeKind : uint
{
    /// <summary>One or more installed store plugins were revoked.</summary>
    Revoked = 1,
    /// <summary>No successful store safety check completed for 30 days.</summary>
    CheckStale = 2,
    /// <summary>An update asks for additional rights and waits for user approval.</summary>
    UpdateRights = 3,
}

/// <summary>Store rows, catalog, or notices changed: re-read the Store scope or Home block.</summary>
public sealed record StoreChangedEvent : FlashEvent;

/// <summary>One or more store plugins were revoked: post one local notification.</summary>
/// <param name="Kind">Notice kind.</param>
/// <param name="NoticeId">Monotonically increasing notice identifier (never reused).</param>
/// <param name="Title">Notification title.</param>
/// <param name="Body">Notification body.</param>
public sealed record StoreNoticeEvent(
    StoreNoticeKind Kind,
    ulong NoticeId,
    string Title,
    string Body) : FlashEvent
{
    /// <summary>Copies a borrowed native payload inside the callback before returning.</summary>
    internal static unsafe StoreNoticeEvent Copy(FlashStoreNoticeEvent* native) =>
        new(
            (StoreNoticeKind)native->kind,
            native->notice_id,
            Strings.Read(native->title),
            Strings.Read(native->body));
}

/// <summary>In-app Plugin Store detail and publish APIs.</summary>
public sealed partial class Core
{
    /// <summary>Returns the typed detail lines for <paramref name="itemKey"/> (RAM only).</summary>
    public unsafe IReadOnlyList<StoreDetailLine> StoreDetail(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var keyBytes = Encoding.UTF8.GetBytes(itemKey);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* keyPtr = keyBytes)
            {
                status = NativeMethods.flash_store_detail(
                    lease.Raw, keyPtr, (nuint)keyBytes.Length, &block, &error);
            }
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.StoreDetail,
            sizeof(FlashStoreDetailLine),
            static (record, bytes, textOffset) =>
            {
                var kind = (StoreLineKind)MemoryMarshal.Read<uint>(record);
                var flags = MemoryMarshal.Read<uint>(record[4..]);
                return new StoreDetailLine(
                    kind,
                    (flags & NativeMethods.FLASH_STORE_LINE_FLAG_NEW) != 0,
                    ListBlock.Text(record, 8, bytes, textOffset));
            });
    }

    /// <summary>Walks <paramref name="folder"/>, runs plugin checks, and prepares a publish draft.
    /// Blocks on filesystem I/O: never call on the UI thread.</summary>
    public unsafe void StorePublishPrepare(string folder) =>
        Call(folder, static (c, a, al, e) => NativeMethods.flash_store_publish_prepare((Native.FlashCore*)c, a, al, e));
}
