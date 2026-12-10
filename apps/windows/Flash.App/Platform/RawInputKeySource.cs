using System.Runtime.InteropServices;
using Flash.Kit.Keys;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input;

namespace Flash.App.Platform;

/// <summary>Raw input for the keyboard and the mouse buttons, delivered to the key thread's window
/// even while Flash is in the background. It never stops the legacy key messages, which Flash's own
/// search field needs.</summary>
internal sealed unsafe class RawInputKeySource(KeyThread thread, bool mouse) : IKeySource
{
    private const ushort GenericPage = 0x01;
    private const ushort KeyboardUsage = 0x06;
    private const ushort MouseUsage = 0x02;
    private const ushort OverrunMakeCode = 0xFF;
    // Any button going down ends a keyword: the caret may have moved.
    private const uint ButtonDowns = PInvoke.RI_MOUSE_LEFT_BUTTON_DOWN | PInvoke.RI_MOUSE_RIGHT_BUTTON_DOWN | PInvoke.RI_MOUSE_MIDDLE_BUTTON_DOWN
        | PInvoke.RI_MOUSE_BUTTON_4_DOWN | PInvoke.RI_MOUSE_BUTTON_5_DOWN;
    private Action<RawKey>? _onKey;
    private Action? _onMouseDown;

    public KeySourceKind Kind => KeySourceKind.Raw;

    private const int HeldByAnotherWindow = -1;

    public bool Start(Action<RawKey> onKey, Action onMouseDown, out int error)
    {
        _onKey = onKey;
        _onMouseDown = onMouseDown;
        // One window per class gets a process's raw input, the last one registered: a class another of
        // Flash's windows already holds is never taken from it.
        var held = Registered();
        bool Taken(ushort usage) => held.Any(r => r.Page == GenericPage && r.Usage == usage && r.Window != 0 && r.Window != (nint)thread.Handle.Value);
        if (Taken(KeyboardUsage))
        {
            error = HeldByAnotherWindow;
            return false;
        }
        if (mouse && Taken(MouseUsage))
        {
            AppLog.Warn("raw mouse input is held by another window: clicks do not reset a keyword");
            mouse = false;
        }
        var devices = stackalloc RAWINPUTDEVICE[2];
        devices[0] = new RAWINPUTDEVICE { usUsagePage = GenericPage, usUsage = KeyboardUsage, dwFlags = RAWINPUTDEVICE_FLAGS.RIDEV_INPUTSINK, hwndTarget = thread.Handle };
        devices[1] = new RAWINPUTDEVICE { usUsagePage = GenericPage, usUsage = MouseUsage, dwFlags = RAWINPUTDEVICE_FLAGS.RIDEV_INPUTSINK, hwndTarget = thread.Handle };
        if (!PInvoke.RegisterRawInputDevices(devices, mouse ? 2u : 1u, (uint)sizeof(RAWINPUTDEVICE)))
        {
            error = Math.Max(Marshal.GetLastPInvokeError(), 1);
            return false;
        }
        error = 0;
        return true;
    }

    public void Stop()
    {
        var usages = KeyFacts.UsagesToRemove(Registered(), (nint)thread.Handle.Value, mouse);
        if (usages.Count == 0)
        {
            return;
        }
        // A removal must name no window, or the call fails.
        var devices = stackalloc RAWINPUTDEVICE[2];
        for (var i = 0; i < usages.Count; i++)
        {
            devices[i] = new RAWINPUTDEVICE { usUsagePage = GenericPage, usUsage = usages[i], dwFlags = RAWINPUTDEVICE_FLAGS.RIDEV_REMOVE, hwndTarget = HWND.Null };
        }
        if (!PInvoke.RegisterRawInputDevices(devices, (uint)usages.Count, (uint)sizeof(RAWINPUTDEVICE)))
        {
            AppLog.Warn($"raw input not removed error={Marshal.GetLastPInvokeError()}");
        }
    }

    public void OnInput(LPARAM lParam)
    {
        var handle = new HRAWINPUT((void*)lParam.Value);
        // One call with a whole RAWINPUT, which holds any keyboard or mouse event: it copies the event or
        // returns -1. Asking for the size first was a second system call on every key.
        var size = (uint)sizeof(RAWINPUT);
        RAWINPUT input;
        if (PInvoke.GetRawInputData(handle, RAW_INPUT_DATA_COMMAND_FLAGS.RID_INPUT, &input, &size, (uint)sizeof(RAWINPUTHEADER)) == unchecked((uint)-1))
        {
            return;
        }
        if (input.header.dwType == (uint)RID_DEVICE_INFO_TYPE.RIM_TYPEMOUSE)
        {
            // Movement wakes the thread too; only a button going down matters.
            if ((input.data.mouse.usButtonFlags & ButtonDowns) != 0)
            {
                _onMouseDown?.Invoke();
            }
            return;
        }
        if (input.header.dwType != (uint)RID_DEVICE_INFO_TYPE.RIM_TYPEKEYBOARD)
        {
            return;
        }
        var keyboard = input.data.keyboard;
        if (keyboard.MakeCode == OverrunMakeCode || keyboard.VKey >= 255)
        {
            return;
        }
        // A missing device handle marks a synthetic event.
        _onKey?.Invoke(new RawKey(
            (keyboard.Flags & PInvoke.RI_KEY_BREAK) != 0,
            keyboard.VKey,
            keyboard.MakeCode,
            (keyboard.Flags & PInvoke.RI_KEY_E0) != 0,
            keyboard.ExtraInformation,
            input.header.hDevice.IsNull,
            keyboard.MakeCode));
    }

    public bool RegistrationHolds() => KeyFacts.RegistrationHolds(Registered(), (nint)thread.Handle.Value, mouse);

    /// <summary>How many classes the process has registered now.</summary>
    public int RegisteredBefore() => Registered().Count;

    // The process's registrations: a first call for the count, then the list.
    private static List<(ushort Page, ushort Usage, nint Window)> Registered()
    {
        var list = new List<(ushort, ushort, nint)>();
        uint count = 0;
        _ = PInvoke.GetRegisteredRawInputDevices(null, &count, (uint)sizeof(RAWINPUTDEVICE));
        if (count == 0 || count > 16)
        {
            return list;
        }
        var devices = stackalloc RAWINPUTDEVICE[(int)count];
        var got = PInvoke.GetRegisteredRawInputDevices(devices, &count, (uint)sizeof(RAWINPUTDEVICE));
        if (got == unchecked((uint)-1))
        {
            return list;
        }
        for (var i = 0; i < got; i++)
        {
            list.Add((devices[i].usUsagePage, devices[i].usUsage, (nint)devices[i].hwndTarget.Value));
        }
        return list;
    }
}
