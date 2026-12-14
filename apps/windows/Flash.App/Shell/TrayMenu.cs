using Flash.Kit.Shell;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.LibraryLoader;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Shell;

/// <summary>The tray menu: a system-drawn popup built from the menu model each time it opens.</summary>
internal static unsafe class TrayMenu
{
    private static bool _themed;

    /// <summary>Shows the menu at the anchor and returns the chosen item, or null on cancel; <paramref name="align"/>
    /// adds TrackPopupMenuEx alignment flags (which corner of the menu sits on the anchor).</summary>
    public static TrayMenuItem? Show(HWND owner, IReadOnlyList<TrayMenuItem> items, int x, int y, TRACK_POPUP_MENU_FLAGS align = 0)
    {
        if (!_themed)
        {
            _themed = true;
            AllowDarkMenus();
        }
        var menu = PInvoke.CreatePopupMenu();
        if (menu.IsNull)
        {
            return null;
        }
        try
        {
            for (var i = 0; i < items.Count; i++)
            {
                var item = items[i];
                if (item.IsSeparator)
                {
                    _ = PInvoke.AppendMenu(menu, MENU_ITEM_FLAGS.MF_SEPARATOR, 0, (PCWSTR)null);
                    continue;
                }
                var flags = MENU_ITEM_FLAGS.MF_STRING | (item.Enabled ? 0 : MENU_ITEM_FLAGS.MF_GRAYED) | (item.Checked ? MENU_ITEM_FLAGS.MF_CHECKED : 0);
                fixed (char* title = item.MenuText)
                {
                    // Ids start at 1: TrackPopupMenuEx returns 0 for a cancel.
                    _ = PInvoke.AppendMenu(menu, flags, (nuint)(i + 1), title);
                }
            }
            // The menu closes on an outside click only when its owner is the foreground window.
            _ = PInvoke.SetForegroundWindow(owner);
            var chosen = PInvoke.TrackPopupMenuEx(menu,
                (uint)(TRACK_POPUP_MENU_FLAGS.TPM_RETURNCMD | TRACK_POPUP_MENU_FLAGS.TPM_RIGHTBUTTON | align), x, y, owner, null);
            // A benign message so the next show of the menu does not vanish at once.
            _ = PInvoke.PostMessage(owner, PInvoke.WM_NULL, default, default);
            var index = (int)chosen.Value - 1;
            return index >= 0 && index < items.Count ? items[index] : null;
        }
        finally
        {
            _ = PInvoke.DestroyMenu(menu);
        }
    }

    // Windows has no documented way to draw a popup menu dark. uxtheme exports two functions by ordinal
    // only: 135 SetPreferredAppMode (since build 18362; Flash needs Windows 11) and 136 FlushMenuThemes.
    // The numbers are those Notepad++ resolves (PowerEditor/src/DarkMode/DarkMode.cpp, commit fa47a0a,
    // "ordinal 135, in 1903" and "ordinal 136"). Both must resolve or neither is called, and the menu
    // stays light.
    private static void AllowDarkMenus()
    {
        const int SetPreferredAppMode = 135;
        const int FlushMenuThemes = 136;
        // PreferredAppMode.AllowDark: menus follow the system's app mode, light or dark.
        const int AllowDark = 1;
        var uxtheme = PInvoke.LoadLibraryEx("uxtheme.dll", LOAD_LIBRARY_FLAGS.LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (uxtheme.IsInvalid)
        {
            return;
        }
        // An ordinal goes in the name's low word with the high word zero.
        var module = (HMODULE)uxtheme.DangerousGetHandle();
        var setMode = PInvoke.GetProcAddress(module, new PCSTR((byte*)SetPreferredAppMode));
        var flush = PInvoke.GetProcAddress(module, new PCSTR((byte*)FlushMenuThemes));
        if (setMode.IsNull || flush.IsNull)
        {
            AppLog.Info("dark menus not available");
            return;
        }
        _ = ((delegate* unmanaged[Stdcall]<int, int>)setMode.Value)(AllowDark);
        ((delegate* unmanaged[Stdcall]<void>)flush.Value)();
    }
}
