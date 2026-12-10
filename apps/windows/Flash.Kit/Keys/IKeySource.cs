namespace Flash.Kit.Keys;

/// <summary>
/// One key event as a key source saw it: never text, never logged. The virtual key is the source's own
/// (raw input reports the generic Shift, Ctrl and Alt keys, the hook the left and right ones).
/// </summary>
/// <param name="Up">A break (key up) event.</param>
/// <param name="VirtualKey">The virtual-key code.</param>
/// <param name="ScanCode">The scan code without its prefix.</param>
/// <param name="Extended">The E0 prefix (the right Ctrl and Alt, the keypad Enter, the arrows).</param>
/// <param name="ExtraInformation">The extra information value, compared with Flash's input tag.</param>
/// <param name="Synthetic">The source's sign that the event did not come from a keyboard device: the
/// hook's injected flag, or raw input's missing device handle.</param>
/// <param name="PacketUnit">For a Unicode packet event, the UTF-16 unit it carries.</param>
public readonly record struct RawKey(
    bool Up,
    ushort VirtualKey,
    ushort ScanCode,
    bool Extended,
    uint ExtraInformation,
    bool Synthetic,
    ushort PacketUnit);

/// <summary>Which key source runs.</summary>
public enum KeySourceKind
{
    /// <summary>No key watcher.</summary>
    None,
    /// <summary>Raw input on the key thread's own window.</summary>
    Raw,
    /// <summary>The low-level keyboard hook on its own thread, the backup.</summary>
    Hook,
}

/// <summary>
/// Where the key thread's events come from. Both sources deliver on the key thread only, which alone maps
/// keys and calls the core; neither ever blocks or alters the user's typing.
/// </summary>
public interface IKeySource
{
    /// <summary>The kind, for the timing line and the Snippets page.</summary>
    KeySourceKind Kind { get; }

    /// <summary>Starts delivering keys and mouse-button downs (on the key thread); false with
    /// <paramref name="error"/> when the source could not start.</summary>
    bool Start(Action<RawKey> onKey, Action onMouseDown, out int error);

    /// <summary>Stops delivering (on the key thread).</summary>
    void Stop();
}

/// <summary>The virtual-key codes the mapper tells apart.</summary>
public static class Vk
{
#pragma warning disable CS1591 // The names are the Windows names of the codes.
    public const ushort Back = 0x08;
    public const ushort Tab = 0x09;
    public const ushort Return = 0x0D;
    public const ushort Shift = 0x10;
    public const ushort Control = 0x11;
    public const ushort Menu = 0x12;
    public const ushort Capital = 0x14;
    public const ushort Escape = 0x1B;
    public const ushort Prior = 0x21;
    public const ushort Down = 0x28;
    public const ushort Insert = 0x2D;
    public const ushort Delete = 0x2E;
    public const ushort LeftWin = 0x5B;
    public const ushort RightWin = 0x5C;
    public const ushort Numpad0 = 0x60;
    public const ushort Numpad9 = 0x69;
    public const ushort F1 = 0x70;
    public const ushort F24 = 0x87;
    public const ushort LeftShift = 0xA0;
    public const ushort RightShift = 0xA1;
    public const ushort LeftControl = 0xA2;
    public const ushort RightControl = 0xA3;
    public const ushort LeftMenu = 0xA4;
    public const ushort RightMenu = 0xA5;
    public const ushort ProcessKey = 0xE5;
    public const ushort Packet = 0xE7;
#pragma warning restore CS1591

    /// <summary>The scan code of the right Shift (the left one is 0x2A).</summary>
    public const ushort RightShiftScan = 0x36;
}
