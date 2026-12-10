using Flash.Kit.Display;
using Windows.Win32;

namespace Flash.App.Platform;

/// <summary>The Key Visualizer's shield question: the focused element's password flag and the foreground
/// window's title, both read on the automation thread, never inside the keyboard hook.</summary>
internal sealed unsafe class UiaFocusProbe(UiaThread uia) : IFocusedFieldProbe
{
    private const int TitleChars = 256;

    public bool Ask(Action<bool?, string?> answer)
    {
        try
        {
            return uia.Ask(isPassword => answer(isPassword, ForegroundTitle()));
        }
        catch (ObjectDisposedException)
        {
            // The automation thread is gone during quit; no answer means protected.
            return false;
        }
    }

    private static string? ForegroundTitle()
    {
        var window = PInvoke.GetForegroundWindow();
        if (window.IsNull)
        {
            return null;
        }
        uint processId;
        _ = PInvoke.GetWindowThreadProcessId(window, &processId);
        // For Flash's own window the call would send a message to the UI thread and wait on it; the
        // password flag alone covers Flash's own fields.
        if (processId == (uint)Environment.ProcessId)
        {
            return null;
        }
        Span<char> buffer = stackalloc char[TitleChars];
        var length = PInvoke.GetWindowText(window, buffer);
        return length > 0 ? new string(buffer[..length]) : null;
    }
}
