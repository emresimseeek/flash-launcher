using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Decision for one address in Flash's web panel; same numbers as <c>FlashWebTarget</c>.</summary>
public enum WebTarget : uint
{
    /// <summary>Never loaded; the app cancels navigation and reports why.</summary>
    Refused = 0,
    /// <summary>Allowed inside Flash's web panel.</summary>
    Panel = 1,
    /// <summary><c>mailto:</c> handed to the system on a user's link click.</summary>
    Os = 2,
}

/// <summary>Flags returned by <see cref="Core.WebCheck"/> (<c>FLASH_WEB_CHECK_FLAG_*</c>).</summary>
[Flags]
public enum WebCheckFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>The address uses plain <c>http</c> on a local host.</summary>
    NotSecure = NativeMethods.FLASH_WEB_CHECK_FLAG_NOT_SECURE,
}

/// <summary>Result of <see cref="Core.WebCheck"/>.</summary>
/// <param name="Target">Whether the address loads in the panel, goes to the OS, or is refused.</param>
/// <param name="Flags">Check flags.</param>
/// <param name="Host">Host substring sliced directly from the input address (empty unless Panel).</param>
/// <param name="KeepMs">Milliseconds a hidden launcher may keep this page; 0 means free at the hide.</param>
public sealed record WebCheck(WebTarget Target, WebCheckFlags Flags, string Host, uint KeepMs);

/// <summary>Page state bits passed to <see cref="Core.WebActions"/> (<c>FLASH_WEB_STATE_*</c>).</summary>
[Flags]
public enum WebState : uint
{
    /// <summary>Idle page with no back or forward history.</summary>
    None = 0,
    /// <summary>The panel can navigate back.</summary>
    CanGoBack = NativeMethods.FLASH_WEB_STATE_CAN_GO_BACK,
    /// <summary>The panel can navigate forward.</summary>
    CanGoForward = NativeMethods.FLASH_WEB_STATE_CAN_GO_FORWARD,
    /// <summary>The panel is currently loading a page.</summary>
    Loading = NativeMethods.FLASH_WEB_STATE_LOADING,
}

/// <summary>Flags passed to <see cref="Core.WebVisit"/> (<c>FLASH_WEB_VISIT_FLAG_*</c>).</summary>
[Flags]
public enum WebVisitFlags : uint
{
    /// <summary>Record a new visit.</summary>
    None = 0,
    /// <summary>Update the title of the address without counting a visit.</summary>
    TitleOnly = NativeMethods.FLASH_WEB_VISIT_FLAG_TITLE_ONLY,
}

public sealed partial class Core
{
    /// <summary>Classifies <paramref name="url"/> for Flash's web panel. Pure, RAM-only, lock-free,
    /// allowed inside the event callback, never logs the address.</summary>
    public unsafe WebCheck WebCheck(string url)
    {
        ArgumentNullException.ThrowIfNull(url);
        var bytes = Encoding.UTF8.GetBytes(url);
        FlashWebCheck raw = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_web_check(
                lease.Raw, ptr, (nuint)bytes.Length, &raw, (uint)sizeof(FlashWebCheck), &error);
        }
        FlashException.Check(status, error);
        var host = raw.host_len > 0 && raw.host_offset + raw.host_len <= (uint)bytes.Length
            ? Encoding.UTF8.GetString(bytes, (int)raw.host_offset, (int)raw.host_len)
            : "";
        return new WebCheck((WebTarget)raw.target, (WebCheckFlags)raw.flags, host, raw.keep_ms);
    }

    /// <summary>Returns the web panel's Ctrl+K / ⌘K actions for <paramref name="state"/>. Lock-free and
    /// allowed inside the event callback.</summary>
    public unsafe IReadOnlyList<RowAction> WebActions(WebState state)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_web_actions(lease.Raw, (uint)state, &block, &error);
        }
        FlashException.Check(status, error);
        var all = ListBlock.Read(block, FlashListKind.RowActions, sizeof(FlashRowActionRecord), Decode);
        return all.OfType<RowAction>().ToList();
    }

    /// <summary>Records a web panel visit (or title-only update) asynchronously through the writer thread.
    /// Must not be called from inside the event callback.</summary>
    public unsafe void WebVisit(string url, string title = "", WebVisitFlags flags = WebVisitFlags.None)
    {
        ArgumentNullException.ThrowIfNull(url);
        ArgumentNullException.ThrowIfNull(title);
        var urlBytes = Encoding.UTF8.GetBytes(url);
        var titleBytes = Encoding.UTF8.GetBytes(title);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* u = urlBytes)
        fixed (byte* t = titleBytes)
        {
            var raw = new FlashWebVisit
            {
                struct_size = (uint)sizeof(FlashWebVisit),
                flags = (uint)flags,
                url = new FlashStr { ptr = u, len = (nuint)urlBytes.Length },
                title = new FlashStr { ptr = t, len = (nuint)titleBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_web_visit(lease.Raw, &raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes one web history entry by <paramref name="id"/>, waiting for disk commit.</summary>
    public unsafe void WebHistoryDelete(long id)
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_web_history_delete(lease.Raw, id, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Removes every web history entry, returning how many rows went.</summary>
    public unsafe ulong WebHistoryClear()
    {
        ulong removed = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_web_history_clear(lease.Raw, &removed, &error);
        }
        FlashException.Check(status, error);
        return removed;
    }
}
