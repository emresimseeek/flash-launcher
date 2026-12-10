using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.FocusDim;

namespace Flash.App.FocusDim;

/// <summary>
/// NativeAOT-compatible Win32 click-through dim overlay window positioned immediately behind the active window.
/// </summary>
internal sealed unsafe partial class Win32FocusDimOverlay : IFocusDimDriver, IDisposable
{
    private const string WindowClassName = "FlashFocusDimOverlayWindow";
    private const uint WsPopup = 0x80000000u;
    private const uint WsExToolWindow = 0x00000080u;
    private const uint WsExTransparent = 0x00000020u;
    private const uint WsExLayered = 0x00080000u;
    private const uint WsExNoActivate = 0x08000000u;
    private const uint OverlayExStyle = WsExLayered | WsExTransparent | WsExToolWindow | WsExNoActivate;
    private const uint LwaAlpha = 0x00000002u;
    private const uint SwpNoActivate = 0x0010u;
    private const uint SwpShowWindow = 0x0040u;
    private const uint SwpHideFlags = 0x0001u | 0x0002u | 0x0004u | SwpNoActivate | 0x0080u;
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;
    private const uint EventSystemForeground = 0x0003u;
    private const uint WinEventOutOfContext = 0x0000u;
    private const uint WmEraseBkgnd = 0x0014u;
    private const int SwHide = 0;

    private static Win32FocusDimOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly FocusDimModel _model;
    private nint _overlayHwnd;
    private nint _bgBrush;
    private nint _winEventHook;
    private bool _disposed;

    public Win32FocusDimOverlay()
    {
        _model = new FocusDimModel((uint)Environment.ProcessId);
    }

    /// <summary>Current status summary (e.g. <c>"Focus Dim · 45%"</c> or <c>"Off"</c>).</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while Focus Dimmer is enabled.</summary>
    public bool IsEnabled => _model.IsEnabled;

    /// <summary>Toggles Focus Dimmer on or off behind the current foreground window.</summary>
    public bool Toggle()
    {
        var (pid, hwnd) = CurrentForeground();
        return _model.Toggle(this, pid, hwnd);
    }

    /// <summary>Applies a preset opacity and enables Focus Dimmer if currently off.</summary>
    public double ApplyPreset(double opacity)
    {
        var (pid, hwnd) = CurrentForeground();
        return _model.SetOpacity(opacity, this, enableIfDisabled: true, pid, hwnd);
    }

    /// <summary>Steps opacity by <paramref name="delta"/> while preserving enabled state.</summary>
    public double StepOpacity(double delta) => _model.StepOpacity(delta, this);

    /// <inheritdoc />
    public bool EnsureOverlay(byte alphaByte)
    {
        if (_disposed)
        {
            return false;
        }
        if (_overlayHwnd != 0 && IsWindow(_overlayHwnd))
        {
            _ = SetLayeredWindowAttributes(_overlayHwnd, 0, alphaByte, LwaAlpha);
            EnsureForegroundHook();
            return true;
        }

        if (_bgBrush == 0)
        {
            _bgBrush = CreateSolidBrush(FocusDimMetrics.OverlayColorRef);
        }
        if (!EnsureWindowClass())
        {
            return false;
        }

        var (x, y, w, h) = VirtualScreenRect();
        var hInstance = GetModuleHandleW(null);
        fixed (char* cls = WindowClassName)
        {
            _overlayHwnd = CreateWindowExW(
                OverlayExStyle,
                cls,
                null,
                WsPopup,
                x,
                y,
                w,
                h,
                0,
                0,
                hInstance,
                0);
        }
        if (_overlayHwnd == 0)
        {
            return false;
        }

        _model.ExcludeWindow(_overlayHwnd);
        _ = SetLayeredWindowAttributes(_overlayHwnd, 0, alphaByte, LwaAlpha);
        EnsureForegroundHook();
        return true;
    }

    /// <inheritdoc />
    public bool UpdateAlpha(byte alphaByte)
    {
        if (_overlayHwnd == 0 || !IsWindow(_overlayHwnd))
        {
            return false;
        }
        return SetLayeredWindowAttributes(_overlayHwnd, 0, alphaByte, LwaAlpha);
    }

    /// <inheritdoc />
    public bool PlaceBehindForeground(nint foregroundHwnd)
    {
        if (_overlayHwnd == 0 || !IsWindow(_overlayHwnd) || foregroundHwnd == 0 || foregroundHwnd == _overlayHwnd || !IsWindow(foregroundHwnd))
        {
            return false;
        }
        var (x, y, w, h) = VirtualScreenRect();
        return SetWindowPos(
            _overlayHwnd,
            foregroundHwnd,
            x,
            y,
            w,
            h,
            SwpNoActivate | SwpShowWindow);
    }

    /// <inheritdoc />
    public void HideOverlay()
    {
        if (_overlayHwnd != 0 && IsWindow(_overlayHwnd))
        {
            _ = SetWindowPos(_overlayHwnd, 0, 0, 0, 0, 0, SwpHideFlags);
            _ = ShowWindow(_overlayHwnd, SwHide);
        }
    }

    /// <inheritdoc />
    public void DestroyOverlay()
    {
        if (_winEventHook != 0)
        {
            _ = UnhookWinEvent(_winEventHook);
            _winEventHook = 0;
        }
        if (ReferenceEquals(_activeInstance, this))
        {
            _activeInstance = null;
        }
        if (_overlayHwnd != 0)
        {
            var hwnd = _overlayHwnd;
            _overlayHwnd = 0;
            _model.IncludeWindow(hwnd);
            if (IsWindow(hwnd))
            {
                _ = DestroyWindow(hwnd);
            }
        }
        if (_bgBrush != 0)
        {
            _ = DeleteObject(_bgBrush);
            _bgBrush = 0;
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _model.Shutdown(this);
    }

    private void EnsureForegroundHook()
    {
        if (_winEventHook != 0)
        {
            return;
        }
        _activeInstance = this;
        _winEventHook = SetWinEventHook(
            EventSystemForeground,
            EventSystemForeground,
            0,
            &OnWinEventForeground,
            0,
            0,
            WinEventOutOfContext);
    }

    private bool EnsureWindowClass()
    {
        if (_classRegistered)
        {
            return true;
        }
        var hInstance = GetModuleHandleW(null);
        fixed (char* cls = WindowClassName)
        {
            var wc = new WndClassExW
            {
                CbSize = (uint)sizeof(WndClassExW),
                LpfnWndProc = &OverlayWndProc,
                HInstance = hInstance,
                HbrBackground = _bgBrush,
                LpszClassName = cls,
            };
            var atom = RegisterClassExW(&wc);
            if (atom != 0)
            {
                _classRegistered = true;
                return true;
            }
            // ERROR_CLASS_ALREADY_EXISTS = 1410
            if (Marshal.GetLastPInvokeError() == 1410)
            {
                _classRegistered = true;
                return true;
            }
            return false;
        }
    }

    private static (uint Pid, nint Hwnd) CurrentForeground()
    {
        var hwnd = GetForegroundWindow();
        if (hwnd == 0)
        {
            return (0, 0);
        }
        uint pid = 0;
        _ = GetWindowThreadProcessId(hwnd, &pid);
        return (pid, hwnd);
    }

    private static (int X, int Y, int W, int H) VirtualScreenRect() =>
        (
            GetSystemMetrics(SmXVirtualScreen),
            GetSystemMetrics(SmYVirtualScreen),
            Math.Max(1, GetSystemMetrics(SmCxVirtualScreen)),
            Math.Max(1, GetSystemMetrics(SmCyVirtualScreen))
        );

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnWinEventForeground(
        nint hWinEventHook,
        uint eventType,
        nint hwnd,
        int idObject,
        int idChild,
        uint idEventThread,
        uint dwmsEventTime)
    {
        var instance = _activeInstance;
        if (instance is null || instance._disposed || hwnd == 0 || hwnd == instance._overlayHwnd)
        {
            return;
        }
        uint pid = 0;
        _ = GetWindowThreadProcessId(hwnd, &pid);
        instance._model.OnForegroundChanged(pid, hwnd, instance);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint OverlayWndProc(nint hwnd, uint msg, nuint wParam, nint lParam)
    {
        if (msg == WmEraseBkgnd && _activeInstance is { _bgBrush: var brush } && brush != 0)
        {
            var rect = new Rect();
            if (GetClientRect(hwnd, &rect))
            {
                _ = FillRect((nint)wParam, &rect, brush);
                return 1;
            }
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WndClassExW
    {
        public uint CbSize;
        public uint Style;
        public delegate* unmanaged[Stdcall]<nint, uint, nuint, nint, nint> LpfnWndProc;
        public int CbClsExtra;
        public int CbWndExtra;
        public nint HInstance;
        public nint HIcon;
        public nint HCursor;
        public nint HbrBackground;
        public char* LpszMenuName;
        public char* LpszClassName;
        public nint HIconSm;
    }

    [LibraryImport("user32.dll", SetLastError = true)]
    private static partial ushort RegisterClassExW(WndClassExW* lpWndClass);

    [LibraryImport("user32.dll", SetLastError = true)]
    private static partial nint CreateWindowExW(
        uint dwExStyle,
        char* lpClassName,
        char* lpWindowName,
        uint dwStyle,
        int x,
        int y,
        int nWidth,
        int nHeight,
        nint hWndParent,
        nint hMenu,
        nint hInstance,
        nint lpParam);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DestroyWindow(nint hWnd);

    [LibraryImport("user32.dll")]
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

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool ShowWindow(nint hWnd, int nCmdShow);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetLayeredWindowAttributes(
        nint hWnd,
        uint crKey,
        byte bAlpha,
        uint dwFlags);

    [LibraryImport("user32.dll")]
    private static partial int GetSystemMetrics(int nIndex);

    [LibraryImport("user32.dll")]
    private static partial nint GetForegroundWindow();

    [LibraryImport("user32.dll")]
    private static partial uint GetWindowThreadProcessId(nint hWnd, uint* lpdwProcessId);

    [LibraryImport("user32.dll")]
    private static partial nint SetWinEventHook(
        uint eventMin,
        uint eventMax,
        nint hmodWinEventProc,
        delegate* unmanaged[Stdcall]<nint, uint, nint, int, int, uint, uint, void> pfnWinEventProc,
        uint idProcess,
        uint idThread,
        uint dwFlags);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool UnhookWinEvent(nint hWinEventHook);

    [LibraryImport("user32.dll")]
    private static partial nint DefWindowProcW(nint hWnd, uint msg, nuint wParam, nint lParam);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetClientRect(nint hWnd, Rect* lpRect);

    [LibraryImport("user32.dll")]
    private static partial int FillRect(nint hDC, Rect* lprc, nint hbr);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateSolidBrush(uint color);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteObject(nint ho);

    [LibraryImport("kernel32.dll")]
    private static partial nint GetModuleHandleW(char* lpModuleName);
}
