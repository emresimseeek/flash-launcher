using Flash.Kit.Paste;
using Windows.Win32;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.App.Platform;

/// <summary>Injects Flash's key arrays with SendInput, each event tagged so Flash's own keys are known.</summary>
internal sealed unsafe class SendInputInjector : IInputInjector
{
    public int Send(IReadOnlyList<KeyStroke> strokes)
    {
        var inputs = new INPUT[strokes.Count];
        for (var i = 0; i < strokes.Count; i++)
        {
            inputs[i] = new INPUT
            {
                type = INPUT_TYPE.INPUT_KEYBOARD,
                Anonymous = new()
                {
                    // A Unicode stroke carries its UTF-16 unit in wScan with wVk 0, as KEYEVENTF_UNICODE requires.
                    ki = strokes[i].Unicode != '\0'
                        ? new KEYBDINPUT
                        {
                            wVk = 0,
                            wScan = strokes[i].Unicode,
                            dwFlags = KEYBD_EVENT_FLAGS.KEYEVENTF_UNICODE | (strokes[i].Up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0),
                            dwExtraInfo = InputTag.Value,
                        }
                        : new KEYBDINPUT
                        {
                            wVk = (VIRTUAL_KEY)strokes[i].VirtualKey,
                            dwFlags = (strokes[i].Up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0)
                                | (VirtualKeys.IsExtended(strokes[i].VirtualKey) ? KEYBD_EVENT_FLAGS.KEYEVENTF_EXTENDEDKEY : 0),
                            dwExtraInfo = InputTag.Value,
                        },
                },
            };
        }
        fixed (INPUT* p = inputs)
        {
            return (int)PInvoke.SendInput((uint)inputs.Length, p, sizeof(INPUT));
        }
    }

    public IReadOnlyList<ushort> HeldModifiers()
    {
        var held = new List<ushort>();
        foreach (var vk in VirtualKeys.Modifiers)
        {
            // The sign bit is set while the key is down.
            if (PInvoke.GetAsyncKeyState(vk) < 0)
            {
                held.Add(vk);
            }
        }
        return held;
    }
}
