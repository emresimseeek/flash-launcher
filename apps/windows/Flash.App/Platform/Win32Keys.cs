using Flash.Kit.Keys;
using Flash.Kit.Paste;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.App.Platform;

/// <summary>Keys to text on the layout of the window in front.</summary>
internal sealed unsafe class Win32KeyText : IKeyText
{
    // Bit 0: menu mode (no Alt+keypad handling); bit 2: the keyboard state the front app relies on, a
    // pending accent included, is left alone.
    private const uint Flags = (1u << 2) | 1u;

    public int Translate(ushort virtualKey, ushort scanCode, ReadOnlySpan<byte> state, Span<char> buffer, nint layout)
    {
        fixed (byte* keys = state)
        fixed (char* text = buffer)
        {
            return PInvoke.ToUnicodeEx(virtualKey, scanCode, keys, text, buffer.Length, Flags, new HKL(layout));
        }
    }

    public bool IsImeLayout(nint layout) => InputLayouts.IsImeLayout(layout);
}

/// <summary>The front as the key thread reads it per key, and as the expansion job checks it.</summary>
internal sealed unsafe class Win32KeyContext(IForegroundProbe front) : IKeyContext, IExpansionChecks
{
    private readonly uint _ownPid = (uint)Environment.ProcessId;

    public nint ForegroundWindow() => (nint)PInvoke.GetForegroundWindow().Value;

    public nint LayoutOf(nint window)
    {
        var thread = PInvoke.GetWindowThreadProcessId(new HWND((void*)window), null);
        return (nint)PInvoke.GetKeyboardLayout(thread).Value;
    }

    public bool IsFlashWindow(nint window)
    {
        if (window == 0)
        {
            return false;
        }
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(new HWND((void*)window), &pid);
        return pid == _ownPid;
    }

    public long Now() => TimingProbe.Now();

    public TargetIntegrity Integrity() => front.Integrity();

    /// <summary>Caps Lock's toggle as this thread sees it, the seed of the tracked state.</summary>
    public static bool CapsLockOn() => (PInvoke.GetKeyState(0x14) & 1) != 0;
}
