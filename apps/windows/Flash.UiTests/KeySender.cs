using System.Diagnostics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.UiTests;

/// <summary>Injected keys. Input goes to whatever is in front, so nothing is sent while a key is held,
/// and every key that goes down comes up again.</summary>
internal static unsafe class KeySender
{
    /// <summary>A key that is down now, or null; checked before every injection.</summary>
    public static VIRTUAL_KEY? HeldKey()
    {
        for (var vk = 1; vk < 255; vk++)
        {
            if ((PInvoke.GetAsyncKeyState(vk) & 0x8000) != 0)
            {
                return (VIRTUAL_KEY)vk;
            }
        }
        return null;
    }

    /// <summary>Presses <paramref name="modifier"/>+<paramref name="key"/> in one SendInput call and returns the
    /// counter read immediately before it.</summary>
    public static long Chord(VIRTUAL_KEY modifier, VIRTUAL_KEY key)
    {
        if (HeldKey() is { } held)
        {
            throw new InvalidOperationException($"key {held} is held; nothing is injected");
        }
        Span<INPUT> inputs =
        [
            Key(modifier, false), Key(key, false), Key(key, true), Key(modifier, true),
        ];
        var t0 = Stopwatch.GetTimestamp();
        fixed (INPUT* p = inputs)
        {
            var sent = PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
            if (sent != inputs.Length)
            {
                // Key-ups for whatever went down, so no key stays held.
                Span<INPUT> ups = [Key(key, true), Key(modifier, true)];
                fixed (INPUT* u = ups)
                {
                    _ = PInvoke.SendInput((uint)ups.Length, u, sizeof(INPUT));
                }
                throw new InvalidOperationException($"SendInput sent {sent} of {inputs.Length}");
            }
        }
        return t0;
    }

    /// <summary>Presses every key in order and releases them in reverse, in one SendInput call.</summary>
    public static void Combo(params VIRTUAL_KEY[] keys)
    {
        if (HeldKey() is { } held)
        {
            throw new InvalidOperationException($"key {held} is held; nothing is injected");
        }
        var inputs = new INPUT[keys.Length * 2];
        for (var i = 0; i < keys.Length; i++)
        {
            inputs[i] = Key(keys[i], false);
            inputs[inputs.Length - 1 - i] = Key(keys[i], true);
        }
        fixed (INPUT* p = inputs)
        {
            _ = PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
        }
    }

    /// <summary>One key down only; the caller must send its <see cref="Up"/>.</summary>
    public static void Down(VIRTUAL_KEY key)
    {
        Span<INPUT> inputs = [Key(key, false)];
        fixed (INPUT* p = inputs)
        {
            _ = PInvoke.SendInput(1, p, sizeof(INPUT));
        }
    }

    /// <summary>One key up.</summary>
    public static void Up(VIRTUAL_KEY key)
    {
        Span<INPUT> inputs = [Key(key, true)];
        fixed (INPUT* p = inputs)
        {
            _ = PInvoke.SendInput(1, p, sizeof(INPUT));
        }
    }

    /// <summary>One key press and release.</summary>
    public static void Press(VIRTUAL_KEY key)
    {
        Span<INPUT> inputs = [Key(key, false), Key(key, true)];
        fixed (INPUT* p = inputs)
        {
            _ = PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
        }
    }

    /// <summary>
    /// Moves the pointer to a screen point as input, not only as a new cursor position: two absolute
    /// moves over the whole virtual desktop, the last one onto the point, so the window under it sees
    /// the pointer arrive. Absolute moves are not scaled by the pointer speed setting as relative ones are.
    /// </summary>
    public static void PointerTo(int x, int y)
    {
        Mouse(MOUSE_EVENT_FLAGS.MOUSEEVENTF_MOVE | MOUSE_EVENT_FLAGS.MOUSEEVENTF_ABSOLUTE | MOUSE_EVENT_FLAGS.MOUSEEVENTF_VIRTUALDESK, Normal(x - 2, true), Normal(y, false));
        Mouse(MOUSE_EVENT_FLAGS.MOUSEEVENTF_MOVE | MOUSE_EVENT_FLAGS.MOUSEEVENTF_ABSOLUTE | MOUSE_EVENT_FLAGS.MOUSEEVENTF_VIRTUALDESK, Normal(x, true), Normal(y, false));
    }

    // 0..65535 across the virtual desktop, the scale absolute input uses.
    private static int Normal(int at, bool horizontal)
    {
        var origin = PInvoke.GetSystemMetrics(horizontal ? SYSTEM_METRICS_INDEX.SM_XVIRTUALSCREEN : SYSTEM_METRICS_INDEX.SM_YVIRTUALSCREEN);
        var size = PInvoke.GetSystemMetrics(horizontal ? SYSTEM_METRICS_INDEX.SM_CXVIRTUALSCREEN : SYSTEM_METRICS_INDEX.SM_CYVIRTUALSCREEN);
        return (int)Math.Round((at - origin) * 65535.0 / (size - 1));
    }

    /// <summary>A relative pointer move, as a mouse in use sends.</summary>
    public static void MoveBy(int dx, int dy) => Mouse(MOUSE_EVENT_FLAGS.MOUSEEVENTF_MOVE, dx, dy);

    /// <summary>Presses or releases the left button where the pointer is.</summary>
    public static void LeftButton(bool down) => Mouse(down ? MOUSE_EVENT_FLAGS.MOUSEEVENTF_LEFTDOWN : MOUSE_EVENT_FLAGS.MOUSEEVENTF_LEFTUP);

    private static void Mouse(MOUSE_EVENT_FLAGS flags, int dx = 0, int dy = 0)
    {
        Span<INPUT> inputs = [new INPUT { type = INPUT_TYPE.INPUT_MOUSE, Anonymous = new() { mi = new MOUSEINPUT { dwFlags = flags, dx = dx, dy = dy } } }];
        fixed (INPUT* p = inputs)
        {
            _ = PInvoke.SendInput(1, p, sizeof(INPUT));
        }
    }

    /// <summary>
    /// Text as a keyboard types it: each character's virtual key, with Shift, Ctrl and Alt as the layout
    /// of <paramref name="target"/>'s thread needs them. A key watcher sees these as it sees typing; an
    /// injected Unicode packet is not a key press. Fails for a character the layout cannot type.
    /// </summary>
    public static unsafe void TypeKeys(string text, HWND target)
    {
        var layout = PInvoke.GetKeyboardLayout(PInvoke.GetWindowThreadProcessId(target, null));
        foreach (var c in text)
        {
            var scan = PInvoke.VkKeyScanEx(c, layout);
            if (scan == -1)
            {
                throw new InvalidOperationException($"the keyboard layout has no key for U+{(int)c:X4}");
            }
            var vk = (VIRTUAL_KEY)(scan & 0xFF);
            var shift = (scan >> 8) & 0xFF;
            var mods = new List<VIRTUAL_KEY>();
            if ((shift & 2) != 0)
            {
                mods.Add(VIRTUAL_KEY.VK_CONTROL);
            }
            if ((shift & 4) != 0)
            {
                mods.Add(VIRTUAL_KEY.VK_MENU);
            }
            if ((shift & 1) != 0)
            {
                mods.Add(VIRTUAL_KEY.VK_SHIFT);
            }
            mods.Add(vk);
            if (HeldKey() is { } held)
            {
                throw new InvalidOperationException($"key {held} is held; nothing is injected");
            }
            // Each key carries its scan code as a keyboard's does, so a watcher that translates by scan code
            // sees what it would see from a person typing.
            var inputs = new INPUT[mods.Count * 2];
            for (var i = 0; i < mods.Count; i++)
            {
                var scanCode = (ushort)PInvoke.MapVirtualKeyEx((uint)mods[i], MAP_VIRTUAL_KEY_TYPE.MAPVK_VK_TO_VSC, layout);
                inputs[i] = Scanned(mods[i], scanCode, false);
                inputs[inputs.Length - 1 - i] = Scanned(mods[i], scanCode, true);
            }
            fixed (INPUT* p = inputs)
            {
                _ = PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
            }
        }
    }

    private static INPUT Scanned(VIRTUAL_KEY vk, ushort scanCode, bool up) => new()
    {
        type = INPUT_TYPE.INPUT_KEYBOARD,
        Anonymous = new() { ki = new KEYBDINPUT { wVk = vk, wScan = scanCode, dwFlags = up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0 } },
    };

    /// <summary>Text as Unicode key events, so the layout does not matter.</summary>
    public static void Type(string text)
    {
        foreach (var c in text)
        {
            Span<INPUT> inputs = [Unicode(c, false), Unicode(c, true)];
            fixed (INPUT* p = inputs)
            {
                _ = PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
            }
        }
    }

    private static INPUT Key(VIRTUAL_KEY vk, bool up) => new()
    {
        type = INPUT_TYPE.INPUT_KEYBOARD,
        Anonymous = new() { ki = new KEYBDINPUT { wVk = vk, dwFlags = up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0 } },
    };

    private static INPUT Unicode(char c, bool up) => new()
    {
        type = INPUT_TYPE.INPUT_KEYBOARD,
        Anonymous = new()
        {
            ki = new KEYBDINPUT
            {
                wScan = c,
                dwFlags = KEYBD_EVENT_FLAGS.KEYEVENTF_UNICODE | (up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0),
            },
        },
    };
}
