using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT-compatible Win32 topmost click-through night warmth and extra dim overlay across the virtual screen.
/// </summary>
internal sealed unsafe partial class Win32NightDimOverlay : INightDimDriver, IDisposable
{
    private const string WindowClassName = "FlashNightDimOverlayWindow";
    private const uint WsPopup = 0x80000000u;
    private const uint WsExTopMost = 0x00000008u;
    private const uint WsExTransparent = 0x00000020u;
    private const uint WsExToolWindow = 0x00000080u;
    private const uint WsExLayered = 0x00080000u;
    private const uint WsExNoActivate = 0x08000000u;
    private const uint OverlayExStyle = WsExLayered | WsExTransparent | WsExToolWindow | WsExNoActivate | WsExTopMost;
    private const uint LwaAlpha = 0x00000002u;
    private const uint SwpNoActivate = 0x0010u;
    private const uint SwpShowWindow = 0x0040u;
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;
    private const uint WmEraseBkgnd = 0x0014u;
    private static readonly nint _hwndTopMost = new(-1);

    private static Win32NightDimOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly NightDimModel _model = new();
    private nint _overlayHwnd;
    private nint _bgBrush;
    private uint _currentColorRef;
    private bool _disposed;

    /// <summary>Current status summary (e.g. <c>"Night Dim · 35% · Warm"</c> or <c>"Night Dim · Off"</c>).</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the overlay is active.</summary>
    public bool IsEnabled => _model.IsEnabled;

    /// <summary>Toggles the night warmth and dim overlay on or off.</summary>
    public bool Toggle() => _model.Toggle(this);

    /// <summary>Applies a named preset and activates the overlay.</summary>
    public bool ApplyPreset(NightDimPreset preset) => _model.ApplyPreset(preset, this);

    /// <summary>Steps dim level while keeping the overlay active if already enabled.</summary>
    public double StepDim(double delta) => _model.StepDim(delta, this);

    /// <inheritdoc />
    public bool ApplyOverlay(uint colorRef, byte alphaByte)
    {
        if (_disposed)
        {
            return false;
        }
        var safeAlpha = Math.Min(alphaByte, NightDimMetrics.MaxAlphaByte);
        ReplaceBrush(colorRef);

        var (x, y, w, h) = VirtualScreenRect();
        if (_overlayHwnd == 0 || !IsWindow(_overlayHwnd))
        {
            if (!EnsureWindowClass())
            {
                return false;
            }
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
        }

        _activeInstance = this;
        _ = SetLayeredWindowAttributes(_overlayHwnd, 0, safeAlpha, LwaAlpha);
        _ = SetWindowPos(_overlayHwnd, _hwndTopMost, x, y, w, h, SwpNoActivate | SwpShowWindow);
        _ = InvalidateRect(_overlayHwnd, null, erase: true);
        return true;
    }

    /// <inheritdoc />
    public void DestroyOverlay()
    {
        if (ReferenceEquals(_activeInstance, this))
        {
            _activeInstance = null;
        }
        if (_overlayHwnd != 0)
        {
            var hwnd = _overlayHwnd;
            _overlayHwnd = 0;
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

    private void ReplaceBrush(uint colorRef)
    {
        if (_bgBrush != 0 && _currentColorRef == colorRef)
        {
            return;
        }
        var next = CreateSolidBrush(colorRef);
        if (next == 0)
        {
            return;
        }
        var previous = _bgBrush;
        _bgBrush = next;
        _currentColorRef = colorRef;
        if (previous != 0)
        {
            _ = DeleteObject(previous);
        }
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
            if (atom != 0 || Marshal.GetLastPInvokeError() == 1410)
            {
                _classRegistered = true;
                return true;
            }
            return false;
        }
    }

    private static (int X, int Y, int W, int H) VirtualScreenRect() =>
        (
            GetSystemMetrics(SmXVirtualScreen),
            GetSystemMetrics(SmYVirtualScreen),
            Math.Max(1, GetSystemMetrics(SmCxVirtualScreen)),
            Math.Max(1, GetSystemMetrics(SmCyVirtualScreen))
        );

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

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetLayeredWindowAttributes(
        nint hWnd,
        uint crKey,
        byte bAlpha,
        uint dwFlags);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool InvalidateRect(
        nint hWnd,
        Rect* lpRect,
        [MarshalAs(UnmanagedType.Bool)] bool erase);

    [LibraryImport("user32.dll")]
    private static partial int GetSystemMetrics(int nIndex);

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
