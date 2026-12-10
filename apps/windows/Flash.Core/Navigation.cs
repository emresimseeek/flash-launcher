using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Flags describing an open window's state and supported actions (<c>FLASH_OPEN_WINDOW_FLAG_*</c>).</summary>
[Flags]
public enum OpenWindowFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Minimized to the Dock or taskbar.</summary>
    Minimized = NativeMethods.FLASH_OPEN_WINDOW_FLAG_MINIMIZED,
    /// <summary>Owning application is hidden (macOS).</summary>
    AppHidden = NativeMethods.FLASH_OPEN_WINDOW_FLAG_APP_HIDDEN,
    /// <summary>Window can be minimized.</summary>
    CanMinimize = NativeMethods.FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE,
    /// <summary>Window can be closed.</summary>
    CanClose = NativeMethods.FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE,
    /// <summary>Window has a full-screen button (macOS).</summary>
    CanFullScreen = NativeMethods.FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN,
    /// <summary>Window can be maximized (Windows).</summary>
    CanMaximize = NativeMethods.FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE,
    /// <summary>Owning application can be hidden (macOS).</summary>
    CanHideApp = NativeMethods.FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP,
    /// <summary>Window is in full screen by frame (macOS, best effort).</summary>
    FullScreen = NativeMethods.FLASH_OPEN_WINDOW_FLAG_FULL_SCREEN,
}

/// <summary>One open window passed to <see cref="Core.SetOpenWindows"/>.</summary>
public sealed record OpenWindowRecord(
    string Token,
    string Title,
    string AppName,
    string IconKey = "",
    OpenWindowFlags Flags = OpenWindowFlags.None);

public sealed partial class Core
{
    /// <summary>Replaces the RAM-only open windows snapshot; an empty list clears it.</summary>
    public unsafe void SetOpenWindows(IReadOnlyList<OpenWindowRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        if (records.Count == 0)
        {
            FlashError* err = null;
            FlashStatus st;
            using (var lease = Acquire())
            {
                st = NativeMethods.flash_open_windows_set(
                    lease.Raw, null, 0, (nuint)sizeof(FlashOpenWindowRecord), &err);
            }
            FlashException.Check(st, err);
            return;
        }
        var pins = new List<GCHandle>(records.Count * 4);
        try
        {
            var native = new FlashOpenWindowRecord[records.Count];
            for (var i = 0; i < records.Count; i++)
            {
                var r = records[i];
                var tokenBytes = Encoding.UTF8.GetBytes(r.Token);
                var titleBytes = Encoding.UTF8.GetBytes(r.Title);
                var appBytes = Encoding.UTF8.GetBytes(r.AppName);
                var iconBytes = Encoding.UTF8.GetBytes(r.IconKey);
                var tokenPin = GCHandle.Alloc(tokenBytes, GCHandleType.Pinned);
                var titlePin = GCHandle.Alloc(titleBytes, GCHandleType.Pinned);
                var appPin = GCHandle.Alloc(appBytes, GCHandleType.Pinned);
                var iconPin = GCHandle.Alloc(iconBytes, GCHandleType.Pinned);
                pins.Add(tokenPin);
                pins.Add(titlePin);
                pins.Add(appPin);
                pins.Add(iconPin);
                native[i] = new FlashOpenWindowRecord
                {
                    token = new FlashStr { ptr = tokenBytes.Length == 0 ? null : (byte*)tokenPin.AddrOfPinnedObject(), len = (nuint)tokenBytes.Length },
                    title = new FlashStr { ptr = titleBytes.Length == 0 ? null : (byte*)titlePin.AddrOfPinnedObject(), len = (nuint)titleBytes.Length },
                    app_name = new FlashStr { ptr = appBytes.Length == 0 ? null : (byte*)appPin.AddrOfPinnedObject(), len = (nuint)appBytes.Length },
                    icon_key = new FlashStr { ptr = iconBytes.Length == 0 ? null : (byte*)iconPin.AddrOfPinnedObject(), len = (nuint)iconBytes.Length },
                    flags = (uint)r.Flags,
                };
            }
            fixed (FlashOpenWindowRecord* ptr = native)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_open_windows_set(
                        lease.Raw, ptr, (nuint)native.Length, (nuint)sizeof(FlashOpenWindowRecord), &err);
                }
                FlashException.Check(st, err);
            }
        }
        finally
        {
            foreach (var pin in pins)
            {
                pin.Free();
            }
        }
    }

    /// <summary>Replaces the RAM-only menu items snapshot; an empty list clears it.</summary>
    public unsafe void SetMenuItems(string iconKey, IReadOnlyList<MenuItemRecord> records)
    {
        ArgumentNullException.ThrowIfNull(iconKey);
        ArgumentNullException.ThrowIfNull(records);
        var iconBytes = Encoding.UTF8.GetBytes(iconKey);
        fixed (byte* iconPtr = iconBytes)
        {
            var rawIcon = iconBytes.Length == 0 ? null : iconPtr;
            if (records.Count == 0)
            {
                FlashError* err = null;
                FlashStatus st;
                using (var lease = Acquire())
                {
                    st = NativeMethods.flash_menu_items_set(
                        lease.Raw, rawIcon, (nuint)iconBytes.Length, null, 0, (nuint)sizeof(FlashMenuItemRecord), &err);
                }
                FlashException.Check(st, err);
                return;
            }
            var pins = new List<GCHandle>(records.Count * 3);
            try
            {
                var native = new FlashMenuItemRecord[records.Count];
                for (var i = 0; i < records.Count; i++)
                {
                    var r = records[i];
                    var tokenBytes = Encoding.UTF8.GetBytes(r.Token);
                    var titleBytes = Encoding.UTF8.GetBytes(r.Title);
                    var shortcutBytes = Encoding.UTF8.GetBytes(r.Shortcut);
                    var tokenPin = GCHandle.Alloc(tokenBytes, GCHandleType.Pinned);
                    var titlePin = GCHandle.Alloc(titleBytes, GCHandleType.Pinned);
                    var shortcutPin = GCHandle.Alloc(shortcutBytes, GCHandleType.Pinned);
                    pins.Add(tokenPin);
                    pins.Add(titlePin);
                    pins.Add(shortcutPin);
                    native[i] = new FlashMenuItemRecord
                    {
                        token = new FlashStr { ptr = tokenBytes.Length == 0 ? null : (byte*)tokenPin.AddrOfPinnedObject(), len = (nuint)tokenBytes.Length },
                        title = new FlashStr { ptr = titleBytes.Length == 0 ? null : (byte*)titlePin.AddrOfPinnedObject(), len = (nuint)titleBytes.Length },
                        shortcut = new FlashStr { ptr = shortcutBytes.Length == 0 ? null : (byte*)shortcutPin.AddrOfPinnedObject(), len = (nuint)shortcutBytes.Length },
                        parent = r.Parent ?? NativeMethods.FLASH_MENU_ITEM_NO_PARENT,
                        flags = (uint)r.Flags,
                    };
                }
                fixed (FlashMenuItemRecord* ptr = native)
                {
                    FlashError* err = null;
                    FlashStatus st;
                    using (var lease = Acquire())
                    {
                        st = NativeMethods.flash_menu_items_set(
                            lease.Raw, rawIcon, (nuint)iconBytes.Length, ptr, (nuint)native.Length, (nuint)sizeof(FlashMenuItemRecord), &err);
                    }
                    FlashException.Check(st, err);
                }
            }
            finally
            {
                foreach (var pin in pins)
                {
                    pin.Free();
                }
            }
        }
    }
}

/// <summary>Flags describing a menu item node (<c>FLASH_MENU_ITEM_FLAG_*</c>).</summary>
[Flags]
public enum MenuItemFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Opens a submenu (path step, never emitted as a row).</summary>
    Submenu = NativeMethods.FLASH_MENU_ITEM_FLAG_SUBMENU,
    /// <summary>Shows a check mark.</summary>
    Checked = NativeMethods.FLASH_MENU_ITEM_FLAG_CHECKED,
    /// <summary>Not enabled when the menus were read.</summary>
    Disabled = NativeMethods.FLASH_MENU_ITEM_FLAG_DISABLED,
}

/// <summary>One menu item or submenu node passed to <see cref="Core.SetMenuItems"/>.</summary>
public sealed record MenuItemRecord(
    string Token,
    string Title,
    string Shortcut = "",
    uint? Parent = null,
    MenuItemFlags Flags = MenuItemFlags.None);
