using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT Win32 9x9 pixel magnifier and live WCAG 2.1 contrast loupe with zero timers, windows or DCs when
/// closed. While open, an invisible surface over the virtual screen takes every click and the keyboard, so a
/// click picks the colour instead of landing on the app underneath.
/// </summary>
internal sealed unsafe partial class Win32ColorLoupeOverlay : IColorLoupeDriver, IDisposable
{
    private const string WindowClassName = "FlashColorLoupeOverlayWindow";
    private const uint WsPopup = 0x80000000u;
    private const uint WsExTopMost = 0x00000008u;
    private const uint WsExToolWindow = 0x00000080u;
    private const uint SwpNoActivate = 0x0010u;
    private const uint SwpShowWindow = 0x0040u;
    private const uint WmPaint = 0x000Fu;
    private const uint WmEraseBkgnd = 0x0014u;
    private const uint WmKeyDown = 0x0100u;
    private const uint WmTimer = 0x0113u;
    private const uint SrcCopy = 0x00CC0020u;
    private const int TransparentBkMode = 1;
    private const int DefaultGuiFont = 17;
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;

    // No redirection surface: the full-screen surface composes to nothing, so it neither hides nor tints the
    // pixels the loupe samples, yet it still hit-tests as a whole and so receives every click.
    private const uint SurfaceExStyle = WsExTopMost | WsExToolWindow | (uint)WINDOW_EX_STYLE.WS_EX_NOREDIRECTIONBITMAP;

    // The magnifier never takes the activation from the surface, which holds the keyboard for Esc, Enter and C.
    private const uint LoupeExStyle = WsExTopMost | WsExToolWindow | (uint)WINDOW_EX_STYLE.WS_EX_NOACTIVATE;

    private static readonly nuint _timerId = 1;
    private static readonly nint _hwndTopMost = new(-1);

    private static Win32ColorLoupeOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly ColorLoupeModel _model = new();
    private readonly Action<string, RgbColor> _copyColor;
    private readonly Action<string?> _setStatus;
    private readonly uint[] _gridColors = new uint[ColorLoupeMetrics.GridSize * ColorLoupeMetrics.GridSize];

    private nint _surfaceHwnd;
    private nint _loupeHwnd;
    private bool _timerActive;
    private bool _disposed;

    public Win32ColorLoupeOverlay(Action<string, RgbColor> copyColor, Action<string?> setStatus)
    {
        _copyColor = copyColor;
        _setStatus = setStatus;
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the live loupe is active.</summary>
    public bool IsActive => _model.IsActive;

    /// <summary>Toggles the live color loupe on or off.</summary>
    public bool Toggle() => _model.Toggle(this);

    /// <summary>Cycles between HEX, RGB, and HSL output formats.</summary>
    public LoupeFormat CycleFormat() => _model.CycleFormat(this);

    /// <summary>Swaps pinned foreground and background contrast colors.</summary>
    public void SwapPinned() => _model.SwapPinned(this);

    /// <inheritdoc />
    public bool StartLoupe()
    {
        if (_disposed || !EnsureWindowClass())
        {
            return false;
        }
        if (_surfaceHwnd != 0 || _loupeHwnd != 0)
        {
            StopLoupe();
        }
        var (cx, cy) = CurrentCursor();
        SampleScreenGrid(cx, cy);
        var screen = VirtualScreenBounds();
        var bounds = ColorLoupeModel.ComputeLoupeBounds(cx, cy, screen);

        var hInstance = GetModuleHandleW(null);
        fixed (char* cls = WindowClassName)
        {
            _surfaceHwnd = CreateWindowExW(
                SurfaceExStyle, cls, null, WsPopup, screen.X, screen.Y, screen.Width, screen.Height, 0, 0, hInstance, 0);
            if (_surfaceHwnd == 0)
            {
                return false;
            }
            // Owned by the surface, so it always stays above it.
            _loupeHwnd = CreateWindowExW(
                LoupeExStyle, cls, null, WsPopup, bounds.X, bounds.Y, bounds.Width, bounds.Height, _surfaceHwnd, 0, hInstance, 0);
        }
        if (_loupeHwnd == 0)
        {
            return false;
        }

        _activeInstance = this;
        _ = SetWindowPos(_surfaceHwnd, _hwndTopMost, screen.X, screen.Y, screen.Width, screen.Height, SwpShowWindow);
        _ = SetForegroundWindow(_surfaceHwnd);
        _ = SetWindowPos(_loupeHwnd, _hwndTopMost, bounds.X, bounds.Y, bounds.Width, bounds.Height, SwpShowWindow | SwpNoActivate);
        _ = InvalidateRect(_loupeHwnd, null, erase: false);

        // Without the timer the loupe would sit frozen over the screen; the model stops it on false.
        _timerActive = SetTimer(_loupeHwnd, _timerId, ColorLoupeMetrics.TickIntervalMs, 0) != 0;
        return _timerActive;
    }

    /// <inheritdoc />
    public void RefreshDisplay()
    {
        if (_loupeHwnd != 0 && IsWindow(_loupeHwnd))
        {
            _ = InvalidateRect(_loupeHwnd, null, erase: false);
        }
    }

    /// <inheritdoc />
    public void StopLoupe()
    {
        // Cleared first: the capture release and the destroys below send messages back into the procedure.
        if (ReferenceEquals(_activeInstance, this))
        {
            _activeInstance = null;
        }
        var loupe = _loupeHwnd;
        var surface = _surfaceHwnd;
        _loupeHwnd = 0;
        _surfaceHwnd = 0;
        if (_timerActive)
        {
            _timerActive = false;
            if (loupe != 0 && IsWindow(loupe))
            {
                _ = KillTimer(loupe, _timerId);
            }
        }
        // Only a capture the loupe took is released; another window of this thread may hold its own.
        var capture = (nint)PInvoke.GetCapture().Value;
        if (capture != 0 && (capture == loupe || capture == surface))
        {
            _ = PInvoke.ReleaseCapture();
        }
        if (loupe != 0 && IsWindow(loupe))
        {
            _ = DestroyWindow(loupe);
        }
        if (surface != 0 && IsWindow(surface))
        {
            _ = DestroyWindow(surface);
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

    private void SampleScreenGrid(int cursorX, int cursorY)
    {
        const int size = ColorLoupeMetrics.GridSize;
        const int half = size / 2;
        var screenDc = GetDC(0);
        if (screenDc == 0)
        {
            return;
        }
        var memDc = CreateCompatibleDC(screenDc);
        var bmp = memDc != 0 ? CreateCompatibleBitmap(screenDc, size, size) : 0;
        if (memDc != 0 && bmp != 0)
        {
            var oldBmp = SelectObject(memDc, bmp);
            if (BitBlt(memDc, 0, 0, size, size, screenDc, cursorX - half, cursorY - half, SrcCopy))
            {
                for (var row = 0; row < size; row++)
                {
                    for (var col = 0; col < size; col++)
                    {
                        var pixel = GetPixel(memDc, col, row);
                        _gridColors[(row * size) + col] = pixel == 0xFFFFFFFFu ? ColorLoupeMetrics.BgColorRef : pixel;
                    }
                }
                var center = _gridColors[(half * size) + half];
                _model.UpdateSample(RgbColor.FromColorRef(center));
            }
            _ = SelectObject(memDc, oldBmp);
        }
        if (bmp != 0)
        {
            _ = DeleteObject(bmp);
        }
        if (memDc != 0)
        {
            _ = DeleteDC(memDc);
        }
        _ = ReleaseDC(0, screenDc);
    }

    private void OnTick()
    {
        if (_disposed || _loupeHwnd == 0 || !IsWindow(_loupeHwnd) || !_model.SamplesLive)
        {
            return;
        }
        var (cx, cy) = CurrentCursor();
        SampleScreenGrid(cx, cy);
        var bounds = ColorLoupeModel.ComputeLoupeBounds(cx, cy, VirtualScreenBounds());
        _ = SetWindowPos(
            _loupeHwnd,
            _hwndTopMost,
            bounds.X,
            bounds.Y,
            bounds.Width,
            bounds.Height,
            SwpNoActivate);
        _ = InvalidateRect(_loupeHwnd, null, erase: false);
    }

    private void Apply(nint hwnd, ColorLoupeInput input)
    {
        var response = _model.Handle(input, this);
        switch (response.Outcome)
        {
            case ColorLoupeOutcome.HoldPointer:
                // Held until the release, so the release comes back here and not to the app underneath.
                _ = PInvoke.SetCapture(new HWND(hwnd));
                break;
            case ColorLoupeOutcome.Picked when response.PickedText is { } formatted:
                _copyColor(formatted, _model.ActiveColor);
                _setStatus($"Picked {formatted}");
                break;
            case ColorLoupeOutcome.Cancelled:
                _setStatus("Color Loupe cancelled");
                break;
            case ColorLoupeOutcome.Pinned:
            case ColorLoupeOutcome.FormatChanged:
                _setStatus(Summary);
                break;
        }
    }

    private void Paint(nint hwnd)
    {
        var ps = new PaintStruct();
        var hdc = BeginPaint(hwnd, &ps);
        if (hdc == 0)
        {
            return;
        }
        try
        {
            var client = new Rect();
            if (!GetClientRect(hwnd, &client))
            {
                return;
            }
            // DC_BRUSH takes its colour from the DC, so one stock brush paints every cell at 60 Hz without
            // creating or deleting a GDI object per cell.
            var dcBrush = (nint)PInvoke.GetStockObject(GET_STOCK_OBJECT_FLAGS.DC_BRUSH).Value;
            var oldBrush = SelectObject(hdc, dcBrush);
            var oldFont = SelectObject(hdc, GetStockObject(DefaultGuiFont));
            try
            {
                PaintContent(hdc, dcBrush, &client);
            }
            finally
            {
                _ = SelectObject(hdc, oldFont);
                _ = SelectObject(hdc, oldBrush);
            }
        }
        finally
        {
            _ = EndPaint(hwnd, &ps);
        }
    }

    private void PaintContent(nint hdc, nint dcBrush, Rect* client)
    {
        FillSolid(hdc, dcBrush, client, ColorLoupeMetrics.BgColorRef);
        FrameSolid(hdc, dcBrush, client, ColorLoupeMetrics.BorderColorRef);

        const int pad = 10;
        const int cell = ColorLoupeMetrics.ZoomFactor;
        const int size = ColorLoupeMetrics.GridSize;
        const int half = size / 2;

        for (var row = 0; row < size; row++)
        {
            for (var col = 0; col < size; col++)
            {
                var pxRect = new Rect
                {
                    Left = pad + (col * cell),
                    Top = pad + (row * cell),
                    Right = pad + ((col + 1) * cell),
                    Bottom = pad + ((row + 1) * cell),
                };
                FillSolid(hdc, dcBrush, &pxRect, _gridColors[(row * size) + col]);
            }
        }

        var centerRect = new Rect
        {
            Left = pad + (half * cell),
            Top = pad + (half * cell),
            Right = pad + ((half + 1) * cell),
            Bottom = pad + ((half + 1) * cell),
        };
        FrameSolid(hdc, dcBrush, &centerRect, ColorLoupeMetrics.PrimaryTextColorRef);

        var gridRight = pad + (size * cell);
        var textX = gridRight + 10;
        _ = SetBkMode(hdc, TransparentBkMode);

        var primaryLine = _model.FormatActiveColor();
        DrawLine(hdc, textX, pad + 2, primaryLine, ColorLoupeMetrics.PrimaryTextColorRef);

        var secondLine = _model.CurrentContrast() is { } wcag
            ? wcag.FormatLine()
            : _model.ActiveColor.FormatRgb();
        DrawLine(hdc, textX, pad + 24, secondLine, ColorLoupeMetrics.PrimaryTextColorRef);

        var hintLine = _model.PinnedForeground is { } fg
            ? $"Pin {fg.FormatHex()}"
            : "P pin  Tab fmt";
        DrawLine(hdc, textX, pad + 48, hintLine, ColorLoupeMetrics.SecondaryTextColorRef);
        DrawLine(hdc, pad, pad + (size * cell) + 8, "Click/Enter pick  Esc cancel", ColorLoupeMetrics.SecondaryTextColorRef);
    }

    private static void FillSolid(nint hdc, nint dcBrush, Rect* rect, uint colorRef)
    {
        _ = PInvoke.SetDCBrushColor(new HDC((void*)hdc), new COLORREF(colorRef));
        _ = FillRect(hdc, rect, dcBrush);
    }

    private static void FrameSolid(nint hdc, nint dcBrush, Rect* rect, uint colorRef)
    {
        _ = PInvoke.SetDCBrushColor(new HDC((void*)hdc), new COLORREF(colorRef));
        _ = FrameRect(hdc, rect, dcBrush);
    }

    private static void DrawLine(nint hdc, int x, int y, string text, uint colorRef)
    {
        _ = SetTextColor(hdc, colorRef);
        fixed (char* ptr = text)
        {
            _ = TextOutW(hdc, x, y, ptr, text.Length);
        }
    }

    private static bool EnsureWindowClass()
    {
        if (_classRegistered)
        {
            return true;
        }
        var hInstance = GetModuleHandleW(null);
        // A shared system cursor: it is never destroyed, and a picker reads best with a crosshair.
        var cursor = PInvoke.LoadCursor(HINSTANCE.Null, PInvoke.IDC_CROSS);
        fixed (char* cls = WindowClassName)
        {
            // No class brush: both windows answer the erase themselves, and a class brush would outlive
            // any brush the loupe deletes.
            var wc = new WndClassExW
            {
                CbSize = (uint)sizeof(WndClassExW),
                LpfnWndProc = &OverlayWndProc,
                HInstance = hInstance,
                HCursor = (nint)cursor.Value,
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

    private static ColorLoupeBounds VirtualScreenBounds() =>
        new(
            GetSystemMetrics(SmXVirtualScreen),
            GetSystemMetrics(SmYVirtualScreen),
            Math.Max(1, GetSystemMetrics(SmCxVirtualScreen)),
            Math.Max(1, GetSystemMetrics(SmCyVirtualScreen)));

    private bool TryHandle(nint hwnd, uint msg, nuint wParam, nint lParam, out nint result)
    {
        result = 0;
        switch (msg)
        {
            case WmTimer when wParam == _timerId:
                OnTick();
                return true;
            case WmEraseBkgnd:
                result = 1;
                return true;
            case WmPaint when hwnd == _loupeHwnd:
                Paint(hwnd);
                return true;
            case PInvoke.WM_MOUSEACTIVATE when hwnd == _loupeHwnd:
                result = (nint)PInvoke.MA_NOACTIVATE;
                return true;
            case PInvoke.WM_LBUTTONDOWN:
                Apply(hwnd, ColorLoupeInput.PrimaryPress);
                return true;
            case PInvoke.WM_LBUTTONUP:
                Apply(hwnd, ColorLoupeInput.PrimaryRelease);
                return true;
            case PInvoke.WM_RBUTTONDOWN:
                Apply(hwnd, ColorLoupeInput.SecondaryPress);
                return true;
            case PInvoke.WM_RBUTTONUP:
                Apply(hwnd, ColorLoupeInput.SecondaryRelease);
                return true;
            case PInvoke.WM_CAPTURECHANGED:
                Apply(hwnd, ColorLoupeInput.CaptureLost);
                return true;
            case PInvoke.WM_ACTIVATE when hwnd == _surfaceHwnd
                && ((uint)wParam & 0xFFFFu) == PInvoke.WA_INACTIVE
                && ColorLoupeModel.IsLostActivation(lParam, _surfaceHwnd, _loupeHwnd):
                Apply(hwnd, ColorLoupeInput.Deactivated);
                return true;
            case WmKeyDown when ColorLoupeModel.InputForKey((uint)wParam) is { } key:
                Apply(hwnd, key);
                return true;
        }
        return false;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint OverlayWndProc(nint hwnd, uint msg, nuint wParam, nint lParam)
    {
        try
        {
            if (_activeInstance is { _disposed: false } instance
                && instance.TryHandle(hwnd, msg, wParam, lParam, out var result))
            {
                return result;
            }
        }
        catch (Exception)
        {
            // Nothing may unwind into user32. A loupe whose procedure failed is closed rather than left
            // covering the screen and taking every click.
            CloseAfterFault();
        }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    private static void CloseAfterFault()
    {
        try
        {
            if (_activeInstance is { } instance)
            {
                instance._model.Cancel(instance);
            }
        }
        catch (Exception)
        {
            // Already inside the procedure's guard; the next toggle starts from a clean state.
        }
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

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetForegroundWindow(nint hWnd);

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
    private static partial int GetSystemMetrics(int nIndex);

    [LibraryImport("user32.dll")]
    private static partial nuint SetTimer(nint hWnd, nuint nIDEvent, uint uElapse, nint lpTimerFunc);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool KillTimer(nint hWnd, nuint uIDEvent);

    [LibraryImport("user32.dll")]
    private static partial nint GetDC(nint hWnd);

    [LibraryImport("user32.dll")]
    private static partial int ReleaseDC(nint hWnd, nint hDC);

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

    [LibraryImport("user32.dll")]
    private static partial int FrameRect(nint hDC, Rect* lprc, nint hbr);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateCompatibleDC(nint hdc);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteDC(nint hdc);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateCompatibleBitmap(nint hdc, int cx, int cy);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool BitBlt(
        nint hdc,
        int x,
        int y,
        int cx,
        int cy,
        nint hdcSrc,
        int x1,
        int y1,
        uint rop);

    [LibraryImport("gdi32.dll")]
    private static partial uint GetPixel(nint hdc, int x, int y);

    [LibraryImport("gdi32.dll")]
    private static partial nint GetStockObject(int i);

    [LibraryImport("gdi32.dll")]
    private static partial nint SelectObject(nint hdc, nint h);

    [LibraryImport("gdi32.dll")]
    private static partial int SetBkMode(nint hdc, int mode);

    [LibraryImport("gdi32.dll")]
    private static partial uint SetTextColor(nint hdc, uint color);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool TextOutW(nint hdc, int x, int y, char* lpString, int c);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteObject(nint ho);

    [LibraryImport("kernel32.dll")]
    private static partial nint GetModuleHandleW(char* lpModuleName);
}
