using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>A rectangle in top-left-origin screen coordinates (y grows downward).</summary>
public readonly record struct WindowRect(double X, double Y, double Width, double Height)
{
    internal FlashWindowRect ToNative() => new() { x = X, y = Y, width = Width, height = Height };

    internal static WindowRect FromNative(FlashWindowRect raw) => new(raw.x, raw.y, raw.width, raw.height);
}

/// <summary>One display's geometry in top-left-origin coordinates.</summary>
public readonly record struct WindowScreen(WindowRect Frame, WindowRect Visible, double Scale = 1.0)
{
    internal FlashWindowScreen ToNative() => new()
    {
        frame = Frame.ToNative(),
        visible = Visible.ToNative(),
        scale = Scale,
    };
}

/// <summary>Bitmask of placement flags returned by <see cref="Core.WindowPlace"/>.</summary>
[Flags]
public enum WindowPlacementFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Target frame equals the current frame within 1 unit.</summary>
    Unchanged = NativeMethods.FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED,
    /// <summary>Restore had no saved prior frame for this window token.</summary>
    NothingToRestore = NativeMethods.FLASH_WINDOW_PLACEMENT_FLAG_NOTHING_TO_RESTORE,
    /// <summary>A display move or display-repeat command ran on one screen.</summary>
    NoOtherScreen = NativeMethods.FLASH_WINDOW_PLACEMENT_FLAG_NO_OTHER_SCREEN,
}

/// <summary>Request passed to <see cref="Core.WindowPlace"/>.</summary>
public sealed record WindowRequest(
    IReadOnlyList<WindowScreen> Screens,
    WindowRect Window,
    ulong WindowToken,
    string Command,
    long LayoutId = 0,
    uint Entry = 0);

/// <summary>Placement result returned by <see cref="Core.WindowPlace"/>.</summary>
public readonly record struct WindowPlacement(uint Screen, WindowRect Frame, WindowPlacementFlags Flags);

/// <summary>Anchor point of a custom window command on its target screen.</summary>
public enum WindowAnchor : uint
{
    /// <summary>Top-left corner.</summary>
    TopLeft = 0,
    /// <summary>Top center.</summary>
    Top = 1,
    /// <summary>Top-right corner.</summary>
    TopRight = 2,
    /// <summary>Left center.</summary>
    Left = 3,
    /// <summary>Screen center.</summary>
    Center = 4,
    /// <summary>Right center.</summary>
    Right = 5,
    /// <summary>Bottom-left corner.</summary>
    BottomLeft = 6,
    /// <summary>Bottom center.</summary>
    Bottom = 7,
    /// <summary>Bottom-right corner.</summary>
    BottomRight = 8,
}

/// <summary>Unit of a custom window command's size or offset.</summary>
public enum WindowUnit : uint
{
    /// <summary>Percentage of the screen's usable dimension.</summary>
    Percent = 0,
    /// <summary>Points (DIPs on Windows), multiplied by scale.</summary>
    Points = 1,
}

/// <summary>A scalar size or offset paired with its unit.</summary>
public readonly record struct WindowLength(double Value, WindowUnit Unit)
{
    internal FlashWindowLength ToNative() => new() { value = Value, unit = (uint)Unit, reserved = 0 };

    internal static WindowLength FromNative(FlashWindowLength raw) => new(raw.value, (WindowUnit)raw.unit);
}

/// <summary>Specification of a user-defined custom window command.</summary>
public sealed record WindowCommandSpec(
    string Name,
    WindowAnchor Anchor,
    WindowLength Width,
    WindowLength Height,
    WindowLength OffsetX = default,
    WindowLength OffsetY = default);

/// <summary>One window command returned by <see cref="Core.WindowCommands"/>.</summary>
public sealed record WindowCommandEntry(
    string ItemKey,
    string Title,
    string IconKey,
    bool IsCustom = false,
    WindowAnchor Anchor = WindowAnchor.TopLeft,
    WindowLength Width = default,
    WindowLength Height = default,
    WindowLength OffsetX = default,
    WindowLength OffsetY = default);

/// <summary>What applying a window layout does to other windows on its screens.</summary>
public enum WindowLayoutOthers : uint
{
    /// <summary>Leave other windows alone.</summary>
    Leave = 0,
    /// <summary>Minimize other windows on screens the layout uses.</summary>
    Minimize = 1,
}

/// <summary>One captured window in a layout save draft.</summary>
public sealed record WindowLayoutDraftWindow(string App, WindowRect Frame);

/// <summary>Draft passed to <see cref="Core.SaveWindowLayout"/>.</summary>
public sealed record WindowLayoutDraft(
    string Name,
    IReadOnlyList<WindowScreen> Screens,
    IReadOnlyList<WindowLayoutDraftWindow> Windows,
    long LayoutId = 0,
    WindowLayoutOthers Others = WindowLayoutOthers.Leave);

/// <summary>One entry of a saved window layout.</summary>
public sealed record WindowLayoutEntry(string App, uint Display, bool OpensApp = true);

/// <summary>One saved window layout returned by <see cref="Core.WindowLayouts"/>.</summary>
public sealed record WindowLayout(
    long Id,
    string ItemKey,
    string Name,
    WindowLayoutOthers Others,
    IReadOnlyList<WindowLayoutEntry> Entries);

/// <summary>Result of <see cref="Core.SaveWindowLayout"/>.</summary>
public readonly record struct SavedWindowLayout(long Id, uint Dropped);

public sealed partial class Core
{
    /// <summary>Computes the target screen and frame for a window command or layout entry.</summary>
    public unsafe WindowPlacement WindowPlace(WindowRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var nativeScreens = new FlashWindowScreen[request.Screens.Count];
        for (int i = 0; i < request.Screens.Count; i++)
        {
            nativeScreens[i] = request.Screens[i].ToNative();
        }
        var cmdBytes = Encoding.UTF8.GetBytes(request.Command ?? string.Empty);
        FlashWindowPlacement placement = default;
        fixed (FlashWindowScreen* screensPtr = nativeScreens)
        fixed (byte* cmdPtr = cmdBytes)
        {
            var nativeReq = new FlashWindowRequest
            {
                struct_size = (uint)sizeof(FlashWindowRequest),
                screen_count = (uint)nativeScreens.Length,
                screens = screensPtr,
                window = request.Window.ToNative(),
                window_token = request.WindowToken,
                command = new FlashStr { ptr = cmdPtr, len = (nuint)cmdBytes.Length },
                layout_id = request.LayoutId,
                entry = request.Entry,
                reserved = 0,
            };
            FlashError* err = null;
            FlashStatus status;
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_window_place(
                    lease.Raw,
                    &nativeReq,
                    &placement,
                    (uint)sizeof(FlashWindowPlacement),
                    &err);
            }
            FlashException.Check(status, err);
        }
        return new WindowPlacement(
            placement.screen,
            WindowRect.FromNative(placement.frame),
            (WindowPlacementFlags)placement.flags);
    }

    /// <summary>Returns every window command (built-ins in table order, then custom commands by id).</summary>
    public unsafe IReadOnlyList<WindowCommandEntry> WindowCommands()
    {
        FlashListHeader* raw = null;
        FlashError* err = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_window_command_list(lease.Raw, &raw, &err);
        }
        FlashException.Check(status, err);
        return ListBlock.Read(raw, FlashListKind.WindowCommands, sizeof(FlashWindowCommandRecord), static (rec, block, textOffset) =>
        {
            var v1 = MemoryMarshal.Read<FlashWindowCommandRecord>(rec);
            bool isCustom = (v1.flags & NativeMethods.FLASH_WINDOW_COMMAND_FLAG_CUSTOM) != 0;
            var itemKey = ListBlock.Text(rec, 0, block, textOffset);
            var title = ListBlock.Text(rec, 8, block, textOffset);
            var iconKey = ListBlock.Text(rec, 16, block, textOffset);
            if (rec.Length >= sizeof(FlashWindowCommandRecordV2))
            {
                var v2 = MemoryMarshal.Read<FlashWindowCommandRecordV2>(rec);
                return new WindowCommandEntry(
                    itemKey,
                    title,
                    iconKey,
                    isCustom,
                    (WindowAnchor)v2.anchor,
                    WindowLength.FromNative(v2.width),
                    WindowLength.FromNative(v2.height),
                    WindowLength.FromNative(v2.offset_x),
                    WindowLength.FromNative(v2.offset_y));
            }
            return new WindowCommandEntry(itemKey, title, iconKey, isCustom);
        });
    }

    /// <summary>Adds a custom window command and returns its id.</summary>
    public unsafe long AddWindowCommand(WindowCommandSpec spec)
    {
        ArgumentNullException.ThrowIfNull(spec);
        var nameBytes = Encoding.UTF8.GetBytes(spec.Name ?? string.Empty);
        long id = 0;
        fixed (byte* namePtr = nameBytes)
        {
            var native = new FlashWindowCommandSpec
            {
                struct_size = (uint)sizeof(FlashWindowCommandSpec),
                anchor = (uint)spec.Anchor,
                name = new FlashStr { ptr = namePtr, len = (nuint)nameBytes.Length },
                width = spec.Width.ToNative(),
                height = spec.Height.ToNative(),
                offset_x = spec.OffsetX.ToNative(),
                offset_y = spec.OffsetY.ToNative(),
            };
            FlashError* err = null;
            FlashStatus status;
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_window_command_add(lease.Raw, &native, &id, &err);
            }
            FlashException.Check(status, err);
        }
        return id;
    }

    /// <summary>Updates an existing custom window command.</summary>
    public unsafe void UpdateWindowCommand(long id, WindowCommandSpec spec)
    {
        ArgumentNullException.ThrowIfNull(spec);
        var nameBytes = Encoding.UTF8.GetBytes(spec.Name ?? string.Empty);
        fixed (byte* namePtr = nameBytes)
        {
            var native = new FlashWindowCommandSpec
            {
                struct_size = (uint)sizeof(FlashWindowCommandSpec),
                anchor = (uint)spec.Anchor,
                name = new FlashStr { ptr = namePtr, len = (nuint)nameBytes.Length },
                width = spec.Width.ToNative(),
                height = spec.Height.ToNative(),
                offset_x = spec.OffsetX.ToNative(),
                offset_y = spec.OffsetY.ToNative(),
            };
            FlashError* err = null;
            FlashStatus status;
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_window_command_update(lease.Raw, id, &native, &err);
            }
            FlashException.Check(status, err);
        }
    }

    /// <summary>Removes a custom window command and cleans its shortcuts.</summary>
    public unsafe void RemoveWindowCommand(long id)
    {
        FlashError* err = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_window_command_remove(lease.Raw, id, &err);
        }
        FlashException.Check(status, err);
    }

    /// <summary>Saves a new window layout or replaces an existing layout's entries.</summary>
    public unsafe SavedWindowLayout SaveWindowLayout(WindowLayoutDraft draft)
    {
        ArgumentNullException.ThrowIfNull(draft);
        var nativeScreens = new FlashWindowScreen[draft.Screens.Count];
        for (int i = 0; i < draft.Screens.Count; i++)
        {
            nativeScreens[i] = draft.Screens[i].ToNative();
        }
        var nameBytes = Encoding.UTF8.GetBytes(draft.Name ?? string.Empty);
        var appBuf = new List<byte>();
        var appRanges = new (int Offset, int Length)[draft.Windows.Count];
        for (int i = 0; i < draft.Windows.Count; i++)
        {
            int off = appBuf.Count;
            var bytes = Encoding.UTF8.GetBytes(draft.Windows[i].App ?? string.Empty);
            appBuf.AddRange(bytes);
            appRanges[i] = (off, bytes.Length);
        }
        var appBytes = appBuf.Count > 0 ? appBuf.ToArray() : new byte[1];
        var nativeWindows = new FlashWindowLayoutDraftWindow[draft.Windows.Count];
        long id = 0;
        uint dropped = 0;
        fixed (byte* appBase = appBytes)
        fixed (FlashWindowScreen* screensPtr = nativeScreens)
        fixed (byte* namePtr = nameBytes)
        {
            for (int i = 0; i < draft.Windows.Count; i++)
            {
                nativeWindows[i] = new FlashWindowLayoutDraftWindow
                {
                    app = new FlashStr { ptr = appBase + appRanges[i].Offset, len = (nuint)appRanges[i].Length },
                    frame = draft.Windows[i].Frame.ToNative(),
                };
            }
            fixed (FlashWindowLayoutDraftWindow* windowsPtr = nativeWindows)
            {
                var nativeDraft = new FlashWindowLayoutDraft
                {
                    struct_size = (uint)sizeof(FlashWindowLayoutDraft),
                    others = (uint)draft.Others,
                    layout_id = draft.LayoutId,
                    name = new FlashStr { ptr = namePtr, len = (nuint)nameBytes.Length },
                    screen_count = (uint)nativeScreens.Length,
                    window_count = (uint)nativeWindows.Length,
                    screens = screensPtr,
                    windows = windowsPtr,
                };
                FlashError* err = null;
                FlashStatus status;
                using (var lease = Acquire())
                {
                    status = NativeMethods.flash_window_layout_save(
                        lease.Raw,
                        &nativeDraft,
                        &id,
                        &dropped,
                        &err);
                }
                FlashException.Check(status, err);
            }
        }
        return new SavedWindowLayout(id, dropped);
    }

    /// <summary>Renames a saved window layout.</summary>
    public unsafe void RenameWindowLayout(long id, string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        var bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            FlashError* err = null;
            FlashStatus status;
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_window_layout_rename(lease.Raw, id, ptr, (nuint)bytes.Length, &err);
            }
            FlashException.Check(status, err);
        }
    }

    /// <summary>Removes a saved window layout and cleans its shortcuts.</summary>
    public unsafe void RemoveWindowLayout(long id)
    {
        FlashError* err = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_window_layout_remove(lease.Raw, id, &err);
        }
        FlashException.Check(status, err);
    }

    /// <summary>Returns every saved window layout in id order with its entries.</summary>
    public unsafe IReadOnlyList<WindowLayout> WindowLayouts()
    {
        FlashListHeader* raw = null;
        FlashError* err = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_window_layout_list(lease.Raw, &raw, &err);
        }
        FlashException.Check(status, err);
        if (raw == null)
        {
            throw new FlashException(FlashErrorKind.Internal, "flash_window_layout_list returned no list", "");
        }
        try
        {
            var header = *raw;
            if (header.layout_version != 1
                || header.list_kind != (uint)FlashListKind.WindowLayouts
                || header.record_size < (uint)sizeof(FlashWindowLayoutRecord))
            {
                throw new FlashException(FlashErrorKind.Internal, "invalid window layout list block", "");
            }
            byte* basePtr = (byte*)raw;
            int headerSize = sizeof(FlashListHeader);
            int itemCount = checked((int)header.item_count);
            int recordSize = checked((int)header.record_size);
            int entriesStart = checked(headerSize + itemCount * recordSize);
            int textOffset = checked((int)header.text_offset);
            int totalLen = checked((int)header.total_len);
            if (entriesStart > textOffset || textOffset > totalLen)
            {
                throw new FlashException(FlashErrorKind.Internal, "window layout list bounds out of range", "");
            }
            int entrySize = sizeof(FlashWindowLayoutEntryRecord);
            int totalEntries = (textOffset - entriesStart) / entrySize;
            string ReadText(FlashTextRef textRef)
            {
                int start = checked(textOffset + (int)textRef.offset);
                int end = checked(start + (int)textRef.len);
                if (end > totalLen)
                {
                    throw new FlashException(FlashErrorKind.Internal, "window layout text ref out of range", "");
                }
                return Encoding.UTF8.GetString(new ReadOnlySpan<byte>(basePtr + start, (int)textRef.len));
            }
            var outList = new List<WindowLayout>(itemCount);
            for (int i = 0; i < itemCount; i++)
            {
                var rec = Unsafe.ReadUnaligned<FlashWindowLayoutRecord>(basePtr + headerSize + i * recordSize);
                int first = checked((int)rec.first_entry);
                int count = checked((int)rec.entry_count);
                if (first + count > totalEntries)
                {
                    throw new FlashException(FlashErrorKind.Internal, "window layout entry range out of bounds", "");
                }
                var entries = new List<WindowLayoutEntry>(count);
                for (int j = first; j < first + count; j++)
                {
                    var entryRec = Unsafe.ReadUnaligned<FlashWindowLayoutEntryRecord>(basePtr + entriesStart + j * entrySize);
                    entries.Add(new WindowLayoutEntry(
                        ReadText(entryRec.app),
                        entryRec.display,
                        (entryRec.flags & NativeMethods.FLASH_WINDOW_LAYOUT_ENTRY_FLAG_OPENS_APP) != 0));
                }
                outList.Add(new WindowLayout(
                    rec.id,
                    ReadText(rec.item_key),
                    ReadText(rec.name),
                    (WindowLayoutOthers)rec.others,
                    entries));
            }
            return outList;
        }
        finally
        {
            NativeMethods.flash_list_free(raw);
        }
    }
}
