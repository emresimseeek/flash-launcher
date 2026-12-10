using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Consent/read state of one running browser in a <see cref="Core.BrowserTabsSet"/> snapshot;
/// same numbers as <c>FlashBrowserTabsState</c>.</summary>
public enum BrowserTabsState : uint
{
    /// <inheritdoc/>
    Listed = 1,
    /// <inheritdoc/>
    Reading = 2,
    /// <inheritdoc/>
    NotAsked = 3,
    /// <inheritdoc/>
    Denied = 4,
    /// <inheritdoc/>
    NoAnswer = 5,
    /// <inheritdoc/>
    Failed = 6,
}

/// <summary>Flag bits for <see cref="BrowserTabRecord.Flags"/>; same bits as <c>FLASH_BROWSER_TAB_FLAG_*</c>.</summary>
[Flags]
public enum BrowserTabFlags : uint
{
    /// <inheritdoc/>
    None = 0,
    /// <inheritdoc/>
    Active = NativeMethods.FLASH_BROWSER_TAB_FLAG_ACTIVE,
    /// <inheritdoc/>
    FrontWindow = NativeMethods.FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW,
}

/// <summary>Flag bits for <see cref="BrowserStateRecord.Flags"/>; same bits as <c>FLASH_BROWSER_FLAG_*</c>.</summary>
[Flags]
public enum BrowserFlags : uint
{
    /// <inheritdoc/>
    None = 0,
    /// <inheritdoc/>
    CanReload = NativeMethods.FLASH_BROWSER_FLAG_CAN_RELOAD,
}

/// <summary>One open browser tab passed inside <see cref="Core.BrowserTabsSet"/>.</summary>
public sealed record BrowserTabRecord(
    string App,
    string Window,
    string Tab,
    string Title,
    string Url,
    BrowserTabFlags Flags = BrowserTabFlags.None);

/// <summary>Per-browser consent and listing state passed inside <see cref="Core.BrowserTabsSet"/>.</summary>
public sealed record BrowserStateRecord(
    string App,
    BrowserTabsState State,
    BrowserFlags Flags = BrowserFlags.None);

public sealed partial class Core
{
    /// <summary>Supplies app-read bookmarks for <paramref name="source"/> (currently Safari on macOS).</summary>
    public unsafe void BookmarksSupply(BookmarkSource source, IReadOnlyList<BookmarkRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var count = records.Count;
        var totalBytes = 0;
        for (var i = 0; i < count; i++)
        {
            var r = records[i];
            totalBytes += Encoding.UTF8.GetByteCount(r.Id)
                + Encoding.UTF8.GetByteCount(r.Title)
                + Encoding.UTF8.GetByteCount(r.Url)
                + Encoding.UTF8.GetByteCount(r.Folder);
        }

        // Pack all strings into one pinned UTF-8 buffer so every FlashStr stays valid during the call.
        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var native = count == 0 ? Array.Empty<FlashBookmarkRecord>() : new FlashBookmarkRecord[count];

        FlashError* error = null;
        FlashStatus status;
        fixed (byte* bufPtr = buffer)
        fixed (FlashBookmarkRecord* recPtr = native)
        {
            var offset = 0;
            for (var i = 0; i < count; i++)
            {
                var r = records[i];
                recPtr[i] = new FlashBookmarkRecord
                {
                    id = PackStr(r.Id, buffer, bufPtr, ref offset),
                    title = PackStr(r.Title, buffer, bufPtr, ref offset),
                    url = PackStr(r.Url, buffer, bufPtr, ref offset),
                    folder = PackStr(r.Folder, buffer, bufPtr, ref offset),
                };
            }

            using (var lease = Acquire())
            {
                status = NativeMethods.flash_bookmarks_supply(
                    lease.Raw,
                    (uint)source,
                    count == 0 ? null : recPtr,
                    (uint)count,
                    &error);
            }
        }

        FlashException.Check(status, error);
    }

    /// <summary>Replaces the live browser tab snapshot held by the Search Tabs plugin while its scope is open.</summary>
    public unsafe void BrowserTabsSet(
        IReadOnlyList<BrowserTabRecord> tabs,
        IReadOnlyList<BrowserStateRecord> states)
    {
        ArgumentNullException.ThrowIfNull(tabs);
        ArgumentNullException.ThrowIfNull(states);

        var tabCount = tabs.Count;
        var stateCount = states.Count;
        var totalBytes = 0;
        for (var i = 0; i < tabCount; i++)
        {
            var t = tabs[i];
            totalBytes += Encoding.UTF8.GetByteCount(t.App)
                + Encoding.UTF8.GetByteCount(t.Window)
                + Encoding.UTF8.GetByteCount(t.Tab)
                + Encoding.UTF8.GetByteCount(t.Title)
                + Encoding.UTF8.GetByteCount(t.Url);
        }
        for (var i = 0; i < stateCount; i++)
        {
            totalBytes += Encoding.UTF8.GetByteCount(states[i].App);
        }

        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var nativeTabs = tabCount == 0 ? Array.Empty<FlashBrowserTab>() : new FlashBrowserTab[tabCount];
        var nativeStates = stateCount == 0 ? Array.Empty<FlashBrowserState>() : new FlashBrowserState[stateCount];

        FlashError* error = null;
        FlashStatus status;
        fixed (byte* bufPtr = buffer)
        fixed (FlashBrowserTab* tabPtr = nativeTabs)
        fixed (FlashBrowserState* statePtr = nativeStates)
        {
            var offset = 0;
            for (var i = 0; i < tabCount; i++)
            {
                var t = tabs[i];
                tabPtr[i] = new FlashBrowserTab
                {
                    app = PackStr(t.App, buffer, bufPtr, ref offset),
                    window = PackStr(t.Window, buffer, bufPtr, ref offset),
                    tab = PackStr(t.Tab, buffer, bufPtr, ref offset),
                    title = PackStr(t.Title, buffer, bufPtr, ref offset),
                    url = PackStr(t.Url, buffer, bufPtr, ref offset),
                    flags = (uint)t.Flags,
                    reserved = 0,
                };
            }
            for (var i = 0; i < stateCount; i++)
            {
                var s = states[i];
                statePtr[i] = new FlashBrowserState
                {
                    app = PackStr(s.App, buffer, bufPtr, ref offset),
                    state = (uint)s.State,
                    flags = (uint)s.Flags,
                };
            }

            var feed = new FlashBrowserTabsFeed
            {
                struct_size = (uint)sizeof(FlashBrowserTabsFeed),
                tab_count = (uint)tabCount,
                tabs = tabCount == 0 ? null : tabPtr,
                state_count = (uint)stateCount,
                reserved = 0,
                states = stateCount == 0 ? null : statePtr,
            };

            using (var lease = Acquire())
            {
                status = NativeMethods.flash_browser_tabs_set(lease.Raw, &feed, &error);
            }
        }

        FlashException.Check(status, error);
    }

    /// <summary>Parses address-bar text into an HTTP(S) URL, or throws <see cref="FlashErrorKind.NotFound"/>.</summary>
    public unsafe string AddressBarUrl(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var bytes = Encoding.UTF8.GetBytes(text);
        FlashStr url;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.flash_address_bar_url(lease.Raw, ptr, (nuint)bytes.Length, &url, &error);
            }
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(url);
        }
        finally
        {
            NativeMethods.flash_string_free(url);
        }
    }

    internal static unsafe FlashStr PackStr(string value, byte[] buffer, byte* bufPtr, ref int offset)
    {
        if (string.IsNullOrEmpty(value))
        {
            return new FlashStr { ptr = null, len = 0 };
        }
        var len = Encoding.UTF8.GetBytes(value, buffer.AsSpan(offset));
        var ptr = bufPtr + offset;
        offset += len;
        return new FlashStr { ptr = ptr, len = (nuint)len };
    }
}
