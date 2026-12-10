using Windows.Win32;
using Windows.Win32.Foundation;

namespace Flash.App.Launcher;

/// <summary>How the panel takes the foreground when it shows; the name goes into the ready line.</summary>
internal interface IForegroundStrategy
{
    /// <summary>The strategy's name in the ready line.</summary>
    string Name { get; }

    /// <summary>Brings <paramref name="window"/> to the foreground; false when Windows denied it.</summary>
    bool BringToFront(HWND window);
}

/// <summary>
/// SetForegroundWindow, then SetActiveWindow, from inside the hotkey's handling: allowed because Flash
/// received the last input event, yet Windows can still deny it, so the result is reported.
/// </summary>
internal sealed class DirectForeground : IForegroundStrategy
{
    /// <inheritdoc />
    public string Name => "direct";

    /// <inheritdoc />
    public bool BringToFront(HWND window)
    {
        var granted = PInvoke.SetForegroundWindow(window);
        _ = PInvoke.SetActiveWindow(window);
        return granted;
    }
}
