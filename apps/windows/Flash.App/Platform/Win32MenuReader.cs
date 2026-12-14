using Flash.Kit.MenuItems;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Com;
using Windows.Win32.UI.Accessibility;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// Reads and runs the menus of another app's window. A classic Win32 menu bar is read from its menu handle,
/// which holds the whole tree (UI Automation shows a classic submenu's items only while it is open, and
/// opening menus in a window behind the launcher would flash them on screen). Any other window is asked
/// through UI Automation for its menu bars and the items they expose without being opened. Everything read
/// is copied into <see cref="MenuDataNode"/>s, so no system object outlives a read. Runs off the UI thread,
/// in the multithreaded apartment, with short UI Automation timeouts so a hung app cannot hold it.
/// </summary>
internal sealed unsafe partial class Win32MenuReader : IMenuReader, IMenuInvoker
{
    private const uint ConnectionTimeoutMs = 1000;
    private const uint TransactionTimeoutMs = 500;
    private const int MaxDepth = 6;
    private const int FocusWaitMs = 400;
    private const int FocusPollMs = 20;

    /// <inheritdoc />
    public IReadOnlyList<IMenuNode> ReadRoots(nint window, CancellationToken ct)
    {
        var hwnd = (HWND)window;
        if (!PInvoke.IsWindow(hwnd))
        {
            return [];
        }
        var menu = PInvoke.GetMenu(hwnd);
        if (!menu.IsNull && PInvoke.GetMenuItemCount(menu) > 0)
        {
            return ReadMenuHandle(menu, 1, ct);
        }
        return WithAutomation<IReadOnlyList<IMenuNode>>(automation => ReadAutomation(automation, hwnd, ct), []);
    }

    /// <inheritdoc />
    public bool Focus(nint window)
    {
        var hwnd = (HWND)window;
        if (!PInvoke.IsWindow(hwnd))
        {
            return false;
        }
        if (PInvoke.IsIconic(hwnd))
        {
            _ = PInvoke.ShowWindow(hwnd, SHOW_WINDOW_CMD.SW_RESTORE);
        }
        _ = PInvoke.SetForegroundWindow(hwnd);
        for (var waited = 0; waited < FocusWaitMs; waited += FocusPollMs)
        {
            if (PInvoke.GetForegroundWindow() == hwnd)
            {
                return true;
            }
            Thread.Sleep(FocusPollMs);
        }
        return false;
    }

    /// <inheritdoc />
    public bool Invoke(nint window, MenuEntry entry)
    {
        ArgumentNullException.ThrowIfNull(entry);
        var hwnd = (HWND)window;
        if (!PInvoke.IsWindow(hwnd) || entry.Node is not MenuDataNode node)
        {
            return false;
        }
        if (node.Source == MenuNodeSource.MenuHandle)
        {
            // What a click on the item sends: WM_COMMAND with the item's id in the low word, 0 in the high
            // word (the source is a menu) and no control handle.
            return PInvoke.PostMessage(hwnd, PInvoke.WM_COMMAND, new WPARAM(node.CommandId & 0xFFFF), default);
        }
        return WithAutomation(automation => InvokeAutomation(automation, hwnd, entry.Path), false);
    }

    private static List<IMenuNode> ReadMenuHandle(HMENU menu, int depth, CancellationToken ct)
    {
        var nodes = new List<IMenuNode>();
        var count = PInvoke.GetMenuItemCount(menu);
        for (var i = 0; i < count && !ct.IsCancellationRequested; i++)
        {
            var info = new MENUITEMINFOW
            {
                cbSize = (uint)sizeof(MENUITEMINFOW),
                fMask = MENU_ITEM_MASK.MIIM_FTYPE | MENU_ITEM_MASK.MIIM_STATE | MENU_ITEM_MASK.MIIM_ID
                    | MENU_ITEM_MASK.MIIM_SUBMENU | MENU_ITEM_MASK.MIIM_STRING,
            };
            // First call with no buffer returns the title's length in cch; the second fills the buffer.
            if (!PInvoke.GetMenuItemInfo(menu, (uint)i, true, &info))
            {
                continue;
            }
            var title = "";
            var owner = (info.fType & MENU_ITEM_TYPE.MFT_OWNERDRAW) != 0;
            if (!owner && info.cch > 0)
            {
                var length = (int)info.cch + 1;
                var buffer = new char[length];
                fixed (char* text = buffer)
                {
                    info.dwTypeData = text;
                    info.cch = (uint)length;
                    if (PInvoke.GetMenuItemInfo(menu, (uint)i, true, &info))
                    {
                        title = new string(text, 0, (int)Math.Min(info.cch, (uint)(length - 1)));
                    }
                }
            }
            var separator = (info.fType & MENU_ITEM_TYPE.MFT_SEPARATOR) != 0;
            var disabled = (info.fState & MENU_ITEM_STATE.MFS_DISABLED) != 0;
            var isChecked = (info.fState & MENU_ITEM_STATE.MFS_CHECKED) != 0;
            var submenu = !info.hSubMenu.IsNull;
            IReadOnlyList<IMenuNode> children = submenu && depth < MaxDepth && !separator
                ? ReadMenuHandle(info.hSubMenu, depth + 1, ct)
                : [];
            nodes.Add(new MenuDataNode(title, "", !disabled, isChecked, separator, submenu, children,
                MenuNodeSource.MenuHandle, info.wID));
        }
        return nodes;
    }

    private static T WithAutomation<T>(Func<Pointer, T> work, T fallback)
    {
        var init = PInvoke.CoInitializeEx(null, COINIT.COINIT_MULTITHREADED);
        try
        {
            if (CUIAutomation8.CreateInstance(out IUIAutomation2* automation).Failed || automation is null)
            {
                AppLog.Warn("menu items: automation object not created");
                return fallback;
            }
            try
            {
                _ = automation->put_ConnectionTimeout(ConnectionTimeoutMs);
                _ = automation->put_TransactionTimeout(TransactionTimeoutMs);
                return work(new Pointer((IUIAutomation*)automation));
            }
            finally
            {
                automation->Release();
            }
        }
        finally
        {
            // Only a successful entry, S_FALSE included, is balanced.
            if (init.Succeeded)
            {
                PInvoke.CoUninitialize();
            }
        }
    }

    /// <summary>An automation object passed into a lambda (pointers cannot be captured).</summary>
    private readonly struct Pointer(IUIAutomation* value)
    {
        public IUIAutomation* Value { get; } = value;
    }
}
