using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT-compatible Win32 topmost click-through cursor spotlight ring overlay with zero timers when disabled.
/// </summary>
internal sealed unsafe partial class Win32CursorSpotlightOverlay : ICursorSpotlightDriver, IDisposable
{
    private const string WindowClassName = "FlashCursorSpotlightOverlayWindow";
    private const uint WsPopup = 0x80000000u;
    private const uint WsExTopMost = 0x00000008u;
    private const uint WsExTransparent = 0x00000020u;
    private const uint WsExToolWindow = 0x00000080u;
    private const uint WsExLayered = 0x00080000u;
    private const uint WsExNoActivate = 0x08000000u;
    private const uint OverlayExStyle = WsExLayered | WsExTransparent | WsExToolWindow | WsExNoActivate | WsExTopMost;
    private const uint LwaColorKey = 0x00000001u;
    private const uint LwaAlpha = 0x00000002u;
    private const uint SwpNoSize = 0x0001u;
    private const uint SwpNoActivate = 0x0010u;
    private const uint SwpShowWindow = 0x0040u;
    private const uint WmPaint = 0x000Fu;
    private const uint WmEraseBkgnd = 0x0014u;
    private const uint WmTimer = 0x0113u;
    private const int PsSolid = 0;
    private const int NullBrush = 5;
    private static readonly nuint _timerId = 1;
    private static readonly nint _hwndTopMost = new(-1);

    private static Win32CursorSpotlightOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly CursorSpotlightModel _model = new();
    private nint _overlayHwnd;
    private nint _keyBrush;
    private nint _ringPen;
    private uint _currentRingColorRef;
    private int _currentStrokePx;
    private bool _timerActive;
    private bool _disposed;

    /// <summary>Current status summary (e.g. <c>"Cursor Spotlight · 44px · Champagne"</c> or <c>"Cursor Spotlight · Off"</c>).</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the spotlight overlay is active.</summary>
    public bool IsEnabled => _model.IsEnabled;

    /// <summary>Toggles the cursor spotlight on or off at the current cursor position.</summary>
    public bool Toggle()
    {
        var (x, y) = CurrentCursor();
        return _model.Toggle(this, x, y);
    }

    /// <summary>Cycles to the next spotlight style and activates/refreshes the ring.</summary>
    public CursorSpotlightStyle CycleStyle()
    {
        var (x, y) = CurrentCursor();
        return _model.CycleStyle(this, x, y);
    }

    /// <summary>Adjusts the spotlight ring radius by <paramref name="deltaPx"/>.</summary>
    public int StepRadius(int deltaPx)
    {
        var (x, y) = CurrentCursor();
        return _model.StepRadius(deltaPx, this, x, y);
    }

    /// <inheritdoc />
    public bool ShowOrUpdate(CursorSpotlightBounds bounds, uint ringColorRef, int strokePx, byte alphaByte)
    {
        if (_disposed)
        {
            return false;
        }
        EnsureGdiObjects(ringColorRef, strokePx);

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
                    bounds.X,
                    bounds.Y,
                    bounds.Width,
                    bounds.Height,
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
        _ = SetLayeredWindowAttributes(
            _overlayHwnd,
            CursorSpotlightMetrics.ColorKeyRef,
            alphaByte,
            LwaColorKey | LwaAlpha);
        _ = SetWindowPos(
            _overlayHwnd,
            _hwndTopMost,
            bounds.X,
            bounds.Y,
            bounds.Width,
            bounds.Height,
            SwpNoActivate | SwpShowWindow);
        _ = InvalidateRect(_overlayHwnd, null, erase: true);

        if (!_timerActive)
        {
            _timerActive = SetTimer(_overlayHwnd, _timerId, CursorSpotlightMetrics.TickIntervalMs, 0) != 0;
        }
        return true;
    }

    /// <inheritdoc />
    public bool MoveTo(int x, int y)
    {
        if (_overlayHwnd == 0 || !IsWindow(_overlayHwnd))
        {
            return false;
        }
        return SetWindowPos(
            _overlayHwnd,
            _hwndTopMost,
            x,
            y,
            0,
            0,
            SwpNoSize | SwpNoActivate);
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
            if (_timerActive)
            {
                _timerActive = false;
                if (IsWindow(hwnd))
                {
                    _ = KillTimer(hwnd, _timerId);
                }
            }
            if (IsWindow(hwnd))
            {
                _ = DestroyWindow(hwnd);
            }
        }
        else
        {
            _timerActive = false;
        }
        if (_ringPen != 0)
        {
            _ = DeleteObject(_ringPen);
            _ringPen = 0;
        }
        if (_keyBrush != 0)
        {
            _ = DeleteObject(_keyBrush);
            _keyBrush = 0;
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

    private void EnsureGdiObjects(uint ringColorRef, int strokePx)
    {
        if (_keyBrush == 0)
        {
            _keyBrush = CreateSolidBrush(CursorSpotlightMetrics.ColorKeyRef);
        }
        if (_ringPen == 0 || _currentRingColorRef != ringColorRef || _currentStrokePx != strokePx)
        {
            var nextPen = CreatePen(PsSolid, Math.Max(1, strokePx), ringColorRef);
            if (nextPen != 0)
            {
                var prev = _ringPen;
                _ringPen = nextPen;
                _currentRingColorRef = ringColorRef;
                _currentStrokePx = strokePx;
                if (prev != 0)
                {
                    _ = DeleteObject(prev);
                }
            }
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
                HbrBackground = _keyBrush,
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

    private static (int X, int Y) CurrentCursor()
    {
        var pt = new Point();
        return GetCursorPos(&pt) ? (pt.X, pt.Y) : (0, 0);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint OverlayWndProc(nint hwnd, uint msg, nuint wParam, nint lParam)
    {
        var instance = _activeInstance;
        if (msg == WmTimer && wParam == _timerId && instance is not null && !instance._disposed)
        {
            var (x, y) = CurrentCursor();
            _ = instance._model.UpdateCursorPosition(x, y, instance);
            return 0;
        }
        if (msg == WmEraseBkgnd)
        {
            return 1;
        }
        if (msg == WmPaint && instance is not null && instance._keyBrush != 0 && instance._ringPen != 0)
        {
            var ps = new PaintStruct();
            var hdc = BeginPaint(hwnd, &ps);
            if (hdc != 0)
            {
                var rect = new Rect();
                if (GetClientRect(hwnd, &rect))
                {
                    _ = FillRect(hdc, &rect, instance._keyBrush);
                    var pad = Math.Max(2, (instance._currentStrokePx / 2) + 1);
                    var oldPen = SelectObject(hdc, instance._ringPen);
                    var oldBrush = SelectObject(hdc, GetStockObject(NullBrush));
                    _ = Ellipse(hdc, rect.Left + pad, rect.Top + pad, rect.Right - pad, rect.Bottom - pad);
                    _ = SelectObject(hdc, oldBrush);
                    _ = SelectObject(hdc, oldPen);
                }
                _ = EndPaint(hwnd, &ps);
                return 0;
            }
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        public int X;
        public int Y;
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
    private struct PaintStruct
    {
        public nint Hdc;
        public int FErase;
        public Rect RcPaint;
        public int FRestore;
        public int FIncUpdate;
        public fixed byte RgbReserved[32];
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
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetCursorPos(Point* lpPoint);

    [LibraryImport("user32.dll")]
    private static partial nuint SetTimer(nint hWnd, nuint nIDEvent, uint uElapse, nint lpTimerFunc);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool KillTimer(nint hWnd, nuint uIDEvent);

    [LibraryImport("user32.dll")]
    private static partial nint BeginPaint(nint hWnd, PaintStruct* lpPaint);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool EndPaint(nint hWnd, PaintStruct* lpPaint);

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
    private static partial nint CreatePen(int iStyle, int cWidth, uint color);

    [LibraryImport("gdi32.dll")]
    private static partial nint GetStockObject(int i);

    [LibraryImport("gdi32.dll")]
    private static partial nint SelectObject(nint hdc, nint h);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool Ellipse(nint hdc, int left, int top, int right, int bottom);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteObject(nint ho);

    [LibraryImport("kernel32.dll")]
    private static partial nint GetModuleHandleW(char* lpModuleName);
}
