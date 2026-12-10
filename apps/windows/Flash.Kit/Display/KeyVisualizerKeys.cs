namespace Flash.Kit.Display;

/// <summary>The modifier keys that were down when a key went down, side by side as the hook read them.</summary>
[Flags]
public enum HeldModifiers : uint
{
    /// <summary>No modifier.</summary>
    None = 0,

    /// <summary>Left Ctrl, which is also the key a layout with AltGr adds under right Alt.</summary>
    LeftCtrl = 1 << 0,

    /// <summary>Right Ctrl.</summary>
    RightCtrl = 1 << 1,

    /// <summary>Left Alt.</summary>
    LeftAlt = 1 << 2,

    /// <summary>Right Alt, AltGr on layouts that have it.</summary>
    RightAlt = 1 << 3,

    /// <summary>Either Shift.</summary>
    Shift = 1 << 4,

    /// <summary>Either Windows key.</summary>
    Win = 1 << 5,
}

/// <summary>Turns what the keyboard hook saw into a <see cref="KeystrokeInput"/>, and carries it across
/// the posted message from the hook thread to the HUD's thread.</summary>
public static class KeyVisualizerKeys
{
    // Above every HeldModifiers bit.
    private const uint ProtectedBit = 1u << 16;

    /// <summary>The key's label and whether it is a special (function, navigation, editing) key, or null
    /// for a key the HUD never shows, such as a modifier pressed alone.</summary>
    public static (string Name, bool IsSpecial)? Name(uint vk)
    {
        if (vk is 0x10 or 0x11 or 0x12 or 0x5B or 0x5C or 0xA0 or 0xA1 or 0xA2 or 0xA3 or 0xA4 or 0xA5)
        {
            return null;
        }
        if (vk is >= 0x70 and <= 0x7B)
        {
            return ($"F{vk - 0x6F}", true);
        }
        if (vk is >= 0x41 and <= 0x5A or >= 0x30 and <= 0x39)
        {
            return (((char)vk).ToString(), false);
        }
        return vk switch
        {
            0x08 => ("Backspace", true),
            0x09 => ("Tab", true),
            0x0D => ("Enter", true),
            0x1B => ("Esc", true),
            0x20 => ("Space", false),
            0x25 => ("Left", true),
            0x26 => ("Up", true),
            0x27 => ("Right", true),
            0x28 => ("Down", true),
            0x2E => ("Del", true),
            _ => null,
        };
    }

    /// <summary>
    /// The keystroke for <paramref name="vk"/> with the modifiers held, or null when the HUD ignores the
    /// key. Right Alt together with left Ctrl is AltGr: the layout adds that Ctrl itself, and the pair types
    /// a character (an @ or a euro sign), so it counts as text, never as a Ctrl+Alt shortcut. A real left
    /// Ctrl plus right Alt shortcut is hidden the same way; showing less is the safe side.
    /// </summary>
    public static KeystrokeInput? Decode(uint vk, HeldModifiers held)
    {
        if (Name(vk) is not { } key)
        {
            return null;
        }
        var altGr = held.HasFlag(HeldModifiers.RightAlt) && held.HasFlag(HeldModifiers.LeftCtrl);
        var ctrl = altGr
            ? held.HasFlag(HeldModifiers.RightCtrl)
            : (held & (HeldModifiers.LeftCtrl | HeldModifiers.RightCtrl)) != 0;
        var alt = altGr
            ? held.HasFlag(HeldModifiers.LeftAlt)
            : (held & (HeldModifiers.LeftAlt | HeldModifiers.RightAlt)) != 0;
        return new KeystrokeInput(
            KeyName: key.Name,
            Ctrl: ctrl,
            Shift: held.HasFlag(HeldModifiers.Shift),
            Alt: alt,
            Win: held.HasFlag(HeldModifiers.Win),
            IsSpecialKey: key.IsSpecial,
            AltGr: altGr);
    }

    /// <summary>Packs the held modifiers and the protection answer read in the hook into one message value.</summary>
    public static uint Pack(HeldModifiers held, bool isProtected) => (uint)held | (isProtected ? ProtectedBit : 0);

    /// <summary>Reads back what <see cref="Pack"/> wrote.</summary>
    public static (HeldModifiers Held, bool IsProtected) Unpack(uint packed) =>
        ((HeldModifiers)(packed & (ProtectedBit - 1)), (packed & ProtectedBit) != 0);
}
