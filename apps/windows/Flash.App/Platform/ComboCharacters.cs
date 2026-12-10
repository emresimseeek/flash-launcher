using Flash.Kit.HotKey;
using Windows.Win32;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.App.Platform;

/// <summary>Whether Ctrl+Alt with a key types a character on the UI thread's layout (AltGr is Ctrl+Alt
/// on many layouts, so such a combo would take the user's character away).</summary>
internal sealed unsafe class ComboCharacters : IComboCharacters
{
    private const byte Down = 0x80;
    // Bit 2: the call leaves the keyboard state alone, so a dead key the user typed is not eaten.
    private const uint KeepState = 1 << 2;

    public bool TypesCharacter(Combo combo)
    {
        var layout = PInvoke.GetKeyboardLayout(0);
        if (KeyCodes.Resolve(combo.Code, new ThreadKeyboardLayout()) is not { } vk)
        {
            return false;
        }
        var state = stackalloc byte[256];
        state[(int)VIRTUAL_KEY.VK_CONTROL] = Down;
        state[(int)VIRTUAL_KEY.VK_MENU] = Down;
        if (combo.Modifiers.HasFlag(HotKeyModifiers.Shift))
        {
            state[(int)VIRTUAL_KEY.VK_SHIFT] = Down;
        }
        var scan = PInvoke.MapVirtualKeyEx(vk, MAP_VIRTUAL_KEY_TYPE.MAPVK_VK_TO_VSC, layout);
        var buffer = stackalloc char[8];
        var written = PInvoke.ToUnicodeEx(vk, scan, state, buffer, 8, KeepState, layout);
        return written != 0;
    }
}
