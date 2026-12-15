namespace Flash.Kit.HotKey;

/// <summary>How one key code of the core reaches Windows.</summary>
public abstract record KeyTarget
{
    /// <summary>A key whose virtual key is the same on every layout.</summary>
    public sealed record Virtual(uint Vk) : KeyTarget;

    /// <summary>A physical key: its virtual key depends on the active layout and is looked up from the scan code.</summary>
    public sealed record Scan(uint ScanCode) : KeyTarget;

    /// <summary>No Windows key can be registered for this code.</summary>
    public sealed record Unsupported : KeyTarget;
}

/// <summary>Turns a scan code into the active layout's virtual key; 0 when the layout has none.</summary>
public interface IKeyboardLayout
{
    /// <summary>The virtual key for <paramref name="scanCode"/> on the current layout, or 0.</summary>
    uint VirtualKeyForScanCode(uint scanCode);
}

/// <summary>
/// The core's key codes (W3C <c>KeyboardEvent.code</c> names, which name physical keys) mapped to Windows.
/// Letters, digits and punctuation move with the layout, so they go through their scan code; navigation,
/// function and numpad keys have one virtual key everywhere.
/// </summary>
public static class KeyCodes
{
    /// <summary>The virtual keys of the layout-independent keys, as the Virtual-Key Codes page lists them.</summary>
    public static class Vk
    {
        /// <summary>VK_BACK.</summary>
        public const uint Back = 0x08;
        /// <summary>VK_TAB.</summary>
        public const uint Tab = 0x09;
        /// <summary>VK_RETURN.</summary>
        public const uint Return = 0x0D;
        /// <summary>VK_ESCAPE.</summary>
        public const uint Escape = 0x1B;
        /// <summary>VK_SPACE.</summary>
        public const uint Space = 0x20;
        /// <summary>VK_PRIOR.</summary>
        public const uint Prior = 0x21;
        /// <summary>VK_NEXT.</summary>
        public const uint Next = 0x22;
        /// <summary>VK_END.</summary>
        public const uint End = 0x23;
        /// <summary>VK_HOME.</summary>
        public const uint Home = 0x24;
        /// <summary>VK_LEFT.</summary>
        public const uint Left = 0x25;
        /// <summary>VK_UP.</summary>
        public const uint Up = 0x26;
        /// <summary>VK_RIGHT.</summary>
        public const uint Right = 0x27;
        /// <summary>VK_DOWN.</summary>
        public const uint Down = 0x28;
        /// <summary>VK_SNAPSHOT, the Print Screen key.</summary>
        public const uint Snapshot = 0x2C;
        /// <summary>VK_INSERT.</summary>
        public const uint Insert = 0x2D;
        /// <summary>VK_DELETE.</summary>
        public const uint Delete = 0x2E;
        /// <summary>VK_NUMPAD0; the numpad digits follow in order.</summary>
        public const uint Numpad0 = 0x60;
        /// <summary>VK_MULTIPLY.</summary>
        public const uint Multiply = 0x6A;
        /// <summary>VK_ADD.</summary>
        public const uint Add = 0x6B;
        /// <summary>VK_SUBTRACT.</summary>
        public const uint Subtract = 0x6D;
        /// <summary>VK_DECIMAL.</summary>
        public const uint Decimal = 0x6E;
        /// <summary>VK_DIVIDE.</summary>
        public const uint Divide = 0x6F;
        /// <summary>VK_F1; F2 to F24 follow in order (VK_F24 is 0x87).</summary>
        public const uint F1 = 0x70;
    }

    // Scan 1 make codes from the keyboard input overview's scan-code table.
    private static readonly Dictionary<string, uint> _scanCodes = new()
    {
        ["KeyA"] = 0x1E,
        ["KeyB"] = 0x30,
        ["KeyC"] = 0x2E,
        ["KeyD"] = 0x20,
        ["KeyE"] = 0x12,
        ["KeyF"] = 0x21,
        ["KeyG"] = 0x22,
        ["KeyH"] = 0x23,
        ["KeyI"] = 0x17,
        ["KeyJ"] = 0x24,
        ["KeyK"] = 0x25,
        ["KeyL"] = 0x26,
        ["KeyM"] = 0x32,
        ["KeyN"] = 0x31,
        ["KeyO"] = 0x18,
        ["KeyP"] = 0x19,
        ["KeyQ"] = 0x10,
        ["KeyR"] = 0x13,
        ["KeyS"] = 0x1F,
        ["KeyT"] = 0x14,
        ["KeyU"] = 0x16,
        ["KeyV"] = 0x2F,
        ["KeyW"] = 0x11,
        ["KeyX"] = 0x2D,
        ["KeyY"] = 0x15,
        ["KeyZ"] = 0x2C,
        ["Digit1"] = 0x02,
        ["Digit2"] = 0x03,
        ["Digit3"] = 0x04,
        ["Digit4"] = 0x05,
        ["Digit5"] = 0x06,
        ["Digit6"] = 0x07,
        ["Digit7"] = 0x08,
        ["Digit8"] = 0x09,
        ["Digit9"] = 0x0A,
        ["Digit0"] = 0x0B,
        ["Minus"] = 0x0C,
        ["Equal"] = 0x0D,
        ["BracketLeft"] = 0x1A,
        ["BracketRight"] = 0x1B,
        ["Backslash"] = 0x2B,
        ["Semicolon"] = 0x27,
        ["Quote"] = 0x28,
        ["Backquote"] = 0x29,
        ["Comma"] = 0x33,
        ["Period"] = 0x34,
        ["Slash"] = 0x35,
        ["IntlBackslash"] = 0x56,
    };

    private static readonly Dictionary<string, uint> _virtuals = new()
    {
        ["Space"] = Vk.Space,
        ["Enter"] = Vk.Return,
        ["Tab"] = Vk.Tab,
        ["Escape"] = Vk.Escape,
        ["Backspace"] = Vk.Back,
        ["Delete"] = Vk.Delete,
        ["Insert"] = Vk.Insert,
        ["PrintScreen"] = Vk.Snapshot,
        ["Home"] = Vk.Home,
        ["End"] = Vk.End,
        ["PageUp"] = Vk.Prior,
        ["PageDown"] = Vk.Next,
        ["ArrowUp"] = Vk.Up,
        ["ArrowDown"] = Vk.Down,
        ["ArrowLeft"] = Vk.Left,
        ["ArrowRight"] = Vk.Right,
        ["NumpadAdd"] = Vk.Add,
        ["NumpadSubtract"] = Vk.Subtract,
        ["NumpadMultiply"] = Vk.Multiply,
        ["NumpadDivide"] = Vk.Divide,
        ["NumpadDecimal"] = Vk.Decimal,
    };

    /// <summary>Where <paramref name="code"/> goes on Windows. NumpadEnter has no virtual key of its own
    /// (it is VK_RETURN, so registering it would take the main Enter too).</summary>
    public static KeyTarget For(string code)
    {
        if (_virtuals.TryGetValue(code, out var vk))
        {
            return new KeyTarget.Virtual(vk);
        }
        if (_scanCodes.TryGetValue(code, out var scan))
        {
            return new KeyTarget.Scan(scan);
        }
        if (code.Length == 7 && code.StartsWith("Numpad", StringComparison.Ordinal) && char.IsAsciiDigit(code[6]))
        {
            return new KeyTarget.Virtual(Vk.Numpad0 + (uint)(code[6] - '0'));
        }
        if (code.Length is 2 or 3 && code[0] == 'F' && code[1] != '0'
            && int.TryParse(code.AsSpan(1), out var n) && n is >= 1 and <= 24)
        {
            return new KeyTarget.Virtual(Vk.F1 + (uint)(n - 1));
        }
        return new KeyTarget.Unsupported();
    }

    /// <summary>The core's code for a key a key event reported, or null when the table has none. Keys
    /// that move with the layout are named by their scan code, so a combo names the same physical key on
    /// every layout.</summary>
    public static string? CodeFor(uint virtualKey, uint scanCode)
    {
        foreach (var (code, vk) in _virtuals)
        {
            if (vk == virtualKey)
            {
                return code;
            }
        }
        if (virtualKey is >= Vk.F1 and < Vk.F1 + 24)
        {
            return $"F{virtualKey - Vk.F1 + 1}";
        }
        if (virtualKey is >= Vk.Numpad0 and < Vk.Numpad0 + 10)
        {
            return $"Numpad{virtualKey - Vk.Numpad0}";
        }
        foreach (var (code, scan) in _scanCodes)
        {
            if (scan == scanCode)
            {
                return code;
            }
        }
        return null;
    }

    /// <summary>The virtual key for <paramref name="code"/> on <paramref name="layout"/>, or null when Windows has none.</summary>
    public static uint? Resolve(string code, IKeyboardLayout layout) => For(code) switch
    {
        KeyTarget.Virtual v => v.Vk,
        KeyTarget.Scan s when layout.VirtualKeyForScanCode(s.ScanCode) is var vk and not 0 => vk,
        _ => null,
    };
}
