namespace Flash.Kit.Paste;

/// <summary>One key event Flash injects: a virtual key, down or up; with <paramref name="Unicode"/> set the event
/// is a KEYEVENTF_UNICODE one carrying that UTF-16 unit and <paramref name="VirtualKey"/> is 0.</summary>
public readonly record struct KeyStroke(ushort VirtualKey, bool Up, char Unicode = '\0');

/// <summary>Sends tagged key events and reads which modifiers the user holds.</summary>
public interface IInputInjector
{
    /// <summary>Sends <paramref name="strokes"/> as one array, each carrying <see cref="InputTag.Value"/>;
    /// returns how many were inserted.</summary>
    int Send(IReadOnlyList<KeyStroke> strokes);

    /// <summary>The modifier keys held down now (their virtual keys).</summary>
    IReadOnlyList<ushort> HeldModifiers();
}

/// <summary>The key codes the paste uses.</summary>
public static class VirtualKeys
{
    /// <summary>VK_SHIFT.</summary>
    public const ushort Shift = 0x10;
    /// <summary>VK_CONTROL.</summary>
    public const ushort Control = 0x11;
    /// <summary>VK_MENU (Alt).</summary>
    public const ushort Alt = 0x12;
    /// <summary>VK_LWIN.</summary>
    public const ushort LeftWin = 0x5B;
    /// <summary>VK_RWIN.</summary>
    public const ushort RightWin = 0x5C;
    /// <summary>VK_LSHIFT.</summary>
    public const ushort LeftShift = 0xA0;
    /// <summary>VK_RSHIFT.</summary>
    public const ushort RightShift = 0xA1;
    /// <summary>VK_LCONTROL.</summary>
    public const ushort LeftControl = 0xA2;
    /// <summary>VK_RCONTROL.</summary>
    public const ushort RightControl = 0xA3;
    /// <summary>VK_LMENU.</summary>
    public const ushort LeftAlt = 0xA4;
    /// <summary>VK_RMENU (AltGr on many layouts).</summary>
    public const ushort RightAlt = 0xA5;
    /// <summary>VK_BACK.</summary>
    public const ushort Back = 0x08;
    /// <summary>The V key.</summary>
    public const ushort V = 0x56;
    /// <summary>VK_INSERT, an E0-prefixed key on the navigation cluster.</summary>
    public const ushort Insert = 0x2D;

    /// <summary>
    /// The modifiers whose state the paste waits on, each side on its own: a key-up of the generic code
    /// may not lift a held right-hand key, and a held AltGr would turn Ctrl+V into Ctrl+Alt+V.
    /// </summary>
    public static readonly ushort[] Modifiers = [LeftShift, RightShift, LeftControl, RightControl, LeftAlt, RightAlt, LeftWin, RightWin];

    /// <summary>Whether the key sits behind the E0 prefix, which only the extended-key flag can say.</summary>
    public static bool IsExtended(ushort vk) => vk is RightControl or RightAlt or LeftWin or RightWin or Insert;
}

/// <summary>
/// A fixed tag Flash puts on every key it injects, so its own keys are told apart from the user's. It is
/// 32 bits because the raw keyboard record carries the extra information as a 32-bit value.
/// </summary>
public static class InputTag
{
    /// <summary>"FLSH".</summary>
    public const uint Value = 0x464C5348;
}
