using System.Runtime.InteropServices;
using Flash.Kit.Windowing;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Windowing;

/// <summary>NativeAOT-compatible Win32 driver and controller for window Always On Top and Opacity.</summary>
internal sealed partial class Win32WindowPinOpacity : IWindowPinOpacityDriver
{
    private const int GwlExStyle = -20;
    private const uint SwpNoSize = 0x0001;
    private const uint SwpNoMove = 0x0002;
    private const uint SwpNoActivate = 0x0010;
    private const uint SwpTopMostFlags = SwpNoMove | SwpNoSize | SwpNoActivate;
    private const uint LwaAlpha = 0x00000002;
    private const nint HwndTopMost = -1;
    private const nint HwndNoTopMost = -2;

    private readonly WindowPinOpacityModel _model = new();

    /// <summary>Underlying tracked state model.</summary>
    public WindowPinOpacityModel Model => _model;

    /// <summary>Toggles always-on-top for <paramref name="hwnd"/>.</summary>
    public (bool Success, bool IsPinned) ToggleAlwaysOnTop(nint hwnd)
    {
        _ = _model.PruneClosed(IsWindowValid);
        return _model.ToggleAlwaysOnTop(hwnd, this);
    }

    /// <summary>Steps opacity for <paramref name="hwnd"/> by <paramref name="delta"/>.</summary>
    public (bool Success, double Opacity) StepOpacity(nint hwnd, double delta)
    {
        _ = _model.PruneClosed(IsWindowValid);
        return _model.StepOpacity(hwnd, delta, this);
    }

    /// <summary>Resets opacity for <paramref name="hwnd"/> back to 100%.</summary>
    public bool ResetOpacity(nint hwnd)
    {
        _ = _model.PruneClosed(IsWindowValid);
        return _model.ResetOpacity(hwnd, this);
    }

    /// <summary>Restores always-on-top and opacity on every tracked window on app shutdown.</summary>
    public int RestoreAll() => _model.RestoreAll(this);

    /// <inheritdoc />
    public bool IsWindowValid(nint hwnd) => hwnd != 0 && IsWindow(hwnd);

    /// <inheritdoc />
    public bool TryGetExStyle(nint hwnd, out nint exStyle)
    {
        exStyle = 0;
        if (!IsWindowValid(hwnd))
        {
            return false;
        }
        SetLastError(0);
        var style = GetWindowLongPtrW(hwnd, GwlExStyle);
        if (style == 0 && Marshal.GetLastPInvokeError() != 0)
        {
            return false;
        }
        exStyle = style;
        return true;
    }

    /// <inheritdoc />
    public bool TrySetAlwaysOnTop(nint hwnd, bool alwaysOnTop)
    {
        if (!IsWindowValid(hwnd))
        {
            return false;
        }
        return SetWindowPos(
            hwnd,
            alwaysOnTop ? HwndTopMost : HwndNoTopMost,
            0,
            0,
            0,
            0,
            SwpTopMostFlags);
    }

    /// <inheritdoc />
    public unsafe bool TrySetOpacity(
        nint hwnd,
        nint originalExStyle,
        bool hadLayeredStyle,
        byte alphaByte,
        bool restoreOriginalStyle)
    {
        if (!IsWindowValid(hwnd))
        {
            return false;
        }

        if (restoreOriginalStyle)
        {
            if (hadLayeredStyle)
            {
                return ApplyLayeredAlphaPreservingColorKey(hwnd, WindowPinOpacityMetrics.MaxAlphaByte);
            }
            if (!TryGetExStyle(hwnd, out var current))
            {
                return false;
            }
            var cleared = (nint)((long)current & ~WindowPinOpacityMetrics.WsExLayered);
            SetLastError(0);
            var prev = SetWindowLongPtrW(hwnd, GwlExStyle, cleared);
            return prev != 0 || Marshal.GetLastPInvokeError() == 0;
        }

        if (!TryGetExStyle(hwnd, out var style))
        {
            return false;
        }
        var alreadyLayered = ((long)style & WindowPinOpacityMetrics.WsExLayered) != 0;
        if (!alreadyLayered)
        {
            var layered = (nint)((long)style | WindowPinOpacityMetrics.WsExLayered);
            SetLastError(0);
            var prev = SetWindowLongPtrW(hwnd, GwlExStyle, layered);
            if (prev == 0 && Marshal.GetLastPInvokeError() != 0)
            {
                return false;
            }
            return SetLayeredWindowAttributes(hwnd, 0, alphaByte, LwaAlpha);
        }
        return ApplyLayeredAlphaPreservingColorKey(hwnd, alphaByte);
    }

    private static unsafe bool ApplyLayeredAlphaPreservingColorKey(nint hwnd, byte alphaByte)
    {
        var nativeHwnd = new HWND((void*)hwnd);
        COLORREF existingColorKey = default;
        byte existingAlpha = 0;
        LAYERED_WINDOW_ATTRIBUTES_FLAGS existingFlags = default;
        if (PInvoke.GetLayeredWindowAttributes(nativeHwnd, &existingColorKey, &existingAlpha, &existingFlags)
            && (existingFlags & LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_COLORKEY) != 0)
        {
            return PInvoke.SetLayeredWindowAttributes(
                nativeHwnd,
                existingColorKey,
                alphaByte,
                LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_COLORKEY | LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_ALPHA);
        }
        return SetLayeredWindowAttributes(hwnd, 0, alphaByte, LwaAlpha);
    }

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsWindow(nint hWnd);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(
        nint hWnd,
        nint hWndInsertAfter,
        int x,
        int y,
        int cx,
        int cy,
        uint uFlags);

    [LibraryImport("user32.dll", EntryPoint = "GetWindowLongPtrW", SetLastError = true)]
    private static partial nint GetWindowLongPtrW(nint hWnd, int nIndex);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
    private static partial nint SetWindowLongPtrW(nint hWnd, int nIndex, nint dwNewLong);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetLayeredWindowAttributes(
        nint hWnd,
        uint crKey,
        byte bAlpha,
        uint dwFlags);

    [LibraryImport("kernel32.dll")]
    private static partial void SetLastError(uint dwErrCode);
}
