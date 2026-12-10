using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.Kit.HotKey;

/// <summary>
/// RegisterHotKey on one window with one id. It lives here, not in the app, so the serialized logic
/// tests can register a rare combo through exactly the code the app uses.
/// </summary>
/// <param name="owner">The window that receives WM_HOTKEY; it must belong to the calling thread.</param>
/// <param name="id">The id WM_HOTKEY carries in wParam.</param>
public sealed class Win32HotkeyRegistrar(nint owner, int id = Win32HotkeyRegistrar.LauncherId) : IHotkeyRegistrar
{
    /// <summary>The launcher hotkey's id in WM_HOTKEY.</summary>
    public const int LauncherId = 1;

    /// <inheritdoc />
    public int Register(HotKeyModifiers flags, uint virtualKey) =>
        // The generated import sets SetLastError, so the error is read right after the call.
        PInvoke.RegisterHotKey(new HWND(owner), id, (HOT_KEY_MODIFIERS)flags, virtualKey) ? 0 : Marshal.GetLastPInvokeError();

    /// <inheritdoc />
    public void Unregister() => _ = PInvoke.UnregisterHotKey(new HWND(owner), id);
}

/// <summary>The keyboard layout of the calling thread, which is the thread that registers the hotkey.</summary>
public sealed class ThreadKeyboardLayout : IKeyboardLayout
{
    /// <inheritdoc />
    public uint VirtualKeyForScanCode(uint scanCode) =>
        PInvoke.MapVirtualKeyEx(scanCode, MAP_VIRTUAL_KEY_TYPE.MAPVK_VSC_TO_VK, PInvoke.GetKeyboardLayout(0));
}
