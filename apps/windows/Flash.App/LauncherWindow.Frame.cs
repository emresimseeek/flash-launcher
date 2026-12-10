using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.HiDpi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App;

/// <summary>The panel's Win32 frame and the monitor scales it is sized for.</summary>
public sealed partial class LauncherWindow
{
    // Without border and title bar the presenter still keeps WS_DLGFRAME on the window, and puts it
    // back when it moves the window: a 3 px frame around the client that DWM draws light grey, so the
    // panel showed a border the design does not have and its content was 6 px short both ways. A
    // subclass answers WM_NCCALCSIZE with the whole window as the client, so no frame is left to draw.
    private unsafe void RemoveFrame()
    {
        if (!PInvoke.SetWindowSubclass(_hwnd, &WholeWindowIsClient, FrameSubclassId, 0))
        {
            AppLog.Warn("window frame subclass not installed");
            return;
        }
        // The new client size applies once the frame is recalculated.
        _ = PInvoke.SetWindowPos(_hwnd, HWND.Null, 0, 0, 0, 0,
            SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_FRAMECHANGED);
    }

    private const nuint FrameSubclassId = 1;

    // Returning 0 for a sizing pass leaves the proposed window rectangle as the client rectangle.
    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static LRESULT WholeWindowIsClient(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam, nuint id, nuint data) =>
        msg == PInvoke.WM_NCCALCSIZE && wParam.Value != 0 ? new LRESULT(0) : PInvoke.DefSubclassProc(hwnd, msg, wParam, lParam);

    // The scale of the monitor the panel goes to. XamlRoot's scale is that of the monitor the window is
    // on now, which is another one when the cursor moved to a monitor of a different scale.
    private unsafe double TargetScale()
    {
        // A one-pixel rectangle at the cursor: the monitor holding it, or the nearest, as DisplayArea picks.
        var at = new RECT { left = _placedAt.X, top = _placedAt.Y, right = _placedAt.X + 1, bottom = _placedAt.Y + 1 };
        var monitor = PInvoke.MonitorFromRect(&at, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        if (PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0)
        {
            return dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI;
        }
        return PInvoke.GetDpiForWindow(_hwnd) / (double)PInvoke.USER_DEFAULT_SCREEN_DPI;
    }

    /// <summary>The largest scale of any monitor now attached, so icons are drawn big enough for all.</summary>
    internal static unsafe double LargestScale()
    {
        // The display list is walked with the Win32 enumeration: the projected DisplayArea list did not
        // cast under NativeAOT (InvalidCastException at start-up).
        var largest = 1.0;
        _ = PInvoke.EnumDisplayMonitors(HDC.Null, null, &OnMonitor, (LPARAM)(nint)(&largest));
        return largest;
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static unsafe BOOL OnMonitor(HMONITOR monitor, HDC dc, RECT* bounds, LPARAM state)
    {
        var largest = (double*)(nint)state.Value;
        if (PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0)
        {
            *largest = Math.Max(*largest, dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI);
        }
        return true;
    }
}
