using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT Win32 multi-monitor Live Screen Annotation &amp; Quick Drawing Overlay.
/// Zero windows, timers, GDI objects, or CPU while inactive; all GDI handles released on close and Dispose.
/// </summary>
internal sealed unsafe partial class Win32ScreenDrawOverlay : IScreenDrawDriver, IDisposable
{
    private const string WindowClassName = "FlashScreenDrawOverlayWindow";
    private const uint WsPopup = 0x80000000u;
    private const uint WsExTopMost = 0x00000008u;
    private const uint WsExToolWindow = 0x00000080u;
    private const uint WsExLayered = 0x00080000u;
    private const uint OverlayExStyle = WsExLayered | WsExTopMost | WsExToolWindow;
    private const uint LwaAlpha = 0x00000002u;
    private const uint SwpShowWindow = 0x0040u;
    private const uint WmPaint = 0x000Fu;
    private const uint WmEraseBkgnd = 0x0014u;
    private const uint WmKeyDown = 0x0100u;
    private const uint WmLButtonDown = 0x0201u;
    private const uint WmMouseMove = 0x0200u;
    private const uint WmLButtonUp = 0x0202u;
    private const uint WmRButtonDown = 0x0204u;
    private const uint WmCaptureChanged = 0x0215u;
    private const int VkEscape = 0x1B;
    private const int VkControl = 0x11;
    private const int Vk1 = 0x31;
    private const int Vk2 = 0x32;
    private const int Vk3 = 0x33;
    private const int Vk4 = 0x34;
    private const int VkC = 0x43;
    private const int VkZ = 0x5A;
    private const int TransparentBkMode = 1;
    private const int NullBrush = 5;
    private const int DefaultGuiFont = 17;
    private const int PsSolid = 0;
    private const int SmCxScreen = 0;
    private const int SmCyScreen = 1;
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;
    private const uint DtCenter = 0x00000001u;
    private const uint DtVCenter = 0x00000004u;
    private const uint DtSingleLine = 0x00000020u;
    private static readonly nint _hwndTopMost = new(-1);

    private static Win32ScreenDrawOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly ScreenDrawModel _model = new();
    private readonly Action<string?> _setStatus;
    private nint _overlayHwnd;
    private nint _backdropBrush;
    private nint _toolbarBrush;
    private nint _surfaceBrush;
    private nint _activeSurfaceBrush;
    private nint _borderBrush;
    private bool _drawing;
    private bool _disposed;

    public Win32ScreenDrawOverlay(Action<string?> setStatus)
    {
        _setStatus = setStatus;
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the annotation overlay is visible.</summary>
    public bool IsActive => _model.IsActive;

    /// <summary>Toggles the Live Screen Annotation overlay on or off.</summary>
    public bool Toggle()
    {
        var active = _model.Toggle(this);
        _setStatus(active ? _model.FormatSummary() : "Screen Draw \u00B7 Off");
        return active;
    }

    /// <inheritdoc />
    public bool ShowOverlay()
    {
        if (_disposed)
        {
            return false;
        }
        EnsureBrushes();
        var virtualRect = VirtualScreenBounds();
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
                    virtualRect.X,
                    virtualRect.Y,
                    virtualRect.Width,
                    virtualRect.Height,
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
        _ = SetLayeredWindowAttributes(_overlayHwnd, 0, ScreenDrawMetrics.OverlayAlphaByte, LwaAlpha);
        _ = SetWindowPos(
            _overlayHwnd,
            _hwndTopMost,
            virtualRect.X,
            virtualRect.Y,
            virtualRect.Width,
            virtualRect.Height,
            SwpShowWindow);
        _ = SetForegroundWindow(_overlayHwnd);
        return true;
    }

    /// <inheritdoc />
    public void RefreshOverlay()
    {
        if (!_disposed && _overlayHwnd != 0 && IsWindow(_overlayHwnd))
        {
            _ = InvalidateRect(_overlayHwnd, null, erase: false);
        }
    }

    /// <inheritdoc />
    public void HideOverlay()
    {
        _drawing = false;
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
        ReleaseBrushes();
        if (!_disposed)
        {
            _setStatus("Screen Draw \u00B7 Off");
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

    private void EnsureBrushes()
    {
        if (_backdropBrush == 0)
        {
            _backdropBrush = CreateSolidBrush(ScreenDrawMetrics.BackdropColorRef);
        }
        if (_toolbarBrush == 0)
        {
            _toolbarBrush = CreateSolidBrush(ScreenDrawMetrics.ToolbarBgColorRef);
        }
        if (_surfaceBrush == 0)
        {
            _surfaceBrush = CreateSolidBrush(ScreenDrawMetrics.SurfaceColorRef);
        }
        if (_activeSurfaceBrush == 0)
        {
            _activeSurfaceBrush = CreateSolidBrush(ScreenDrawMetrics.ActiveSurfaceColorRef);
        }
        if (_borderBrush == 0)
        {
            _borderBrush = CreateSolidBrush(ScreenDrawMetrics.BorderColorRef);
        }
    }

    private void ReleaseBrushes()
    {
        ReleaseGdi(ref _backdropBrush);
        ReleaseGdi(ref _toolbarBrush);
        ReleaseGdi(ref _surfaceBrush);
        ReleaseGdi(ref _activeSurfaceBrush);
        ReleaseGdi(ref _borderBrush);
    }

    private static void ReleaseGdi(ref nint handle)
    {
        if (handle != 0)
        {
            _ = DeleteObject(handle);
            handle = 0;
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
        var client = new Rect();
        if (GetClientRect(hwnd, &client))
        {
            _ = FillRect(hdc, &client, _backdropBrush);

            foreach (var stroke in _model.Strokes)
            {
                DrawStrokeGdi(hdc, stroke);
            }
            if (_model.ActiveStroke is { } active)
            {
                DrawStrokeGdi(hdc, active);
            }

            PaintToolbar(hdc);
        }
        _ = EndPaint(hwnd, &ps);
    }

    private static void DrawStrokeGdi(nint hdc, DrawStroke stroke)
    {
        if (stroke.Points.Count == 0)
        {
            return;
        }
        var width = stroke.Tool == DrawTool.Highlight
            ? Math.Max(12, stroke.ThicknessPx * 3)
            : stroke.ThicknessPx;
        var pen = CreatePen(PsSolid, width, ScreenDrawMetrics.InkColorRef(stroke.Ink));
        if (pen == 0)
        {
            return;
        }
        var oldPen = SelectObject(hdc, pen);
        var oldBrush = SelectObject(hdc, GetStockObject(NullBrush));

        try
        {
            switch (stroke.Tool)
            {
                case DrawTool.Freehand:
                case DrawTool.Highlight:
                    if (stroke.Points.Count == 1)
                    {
                        var p = stroke.Points[0];
                        _ = MoveToEx(hdc, p.X, p.Y, 0);
                        _ = LineTo(hdc, p.X + 1, p.Y + 1);
                    }
                    else
                    {
                        var pts = new Point[stroke.Points.Count];
                        for (var i = 0; i < stroke.Points.Count; i++)
                        {
                            pts[i] = new Point { X = stroke.Points[i].X, Y = stroke.Points[i].Y };
                        }
                        fixed (Point* pPts = pts)
                        {
                            _ = Polyline(hdc, pPts, pts.Length);
                        }
                    }
                    break;
                case DrawTool.Arrow:
                    var start = stroke.Start;
                    var end = stroke.End;
                    _ = MoveToEx(hdc, start.X, start.Y, 0);
                    _ = LineTo(hdc, end.X, end.Y);
                    var head = ScreenDrawModel.ComputeArrowHead(start, end, wingLength: Math.Max(14.0, width * 3.5));
                    _ = MoveToEx(hdc, head.Tip.X, head.Tip.Y, 0);
                    _ = LineTo(hdc, head.LeftWing.X, head.LeftWing.Y);
                    _ = MoveToEx(hdc, head.Tip.X, head.Tip.Y, 0);
                    _ = LineTo(hdc, head.RightWing.X, head.RightWing.Y);
                    break;
                case DrawTool.Rectangle:
                    var a = stroke.Start;
                    var b = stroke.End;
                    var left = Math.Min(a.X, b.X);
                    var top = Math.Min(a.Y, b.Y);
                    var right = Math.Max(a.X, b.X);
                    var bottom = Math.Max(a.Y, b.Y);
                    _ = Rectangle(hdc, left, top, right, bottom);
                    break;
            }
        }
        finally
        {
            _ = SelectObject(hdc, oldBrush);
            _ = SelectObject(hdc, oldPen);
            _ = DeleteObject(pen);
        }
    }

    private void PaintToolbar(nint hdc)
    {
        var bar = ScreenDrawModel.ToolbarBounds(VirtualScreenBounds(), PrimaryScreenBounds());
        var barRect = ToWinRect(bar);
        _ = FillRect(hdc, &barRect, _toolbarBrush);
        _ = FrameRect(hdc, &barRect, _borderBrush);

        var oldFont = SelectObject(hdc, GetStockObject(DefaultGuiFont));
        _ = SetBkMode(hdc, TransparentBkMode);

        var items = BuildToolbarItems(bar);
        foreach (var item in items)
        {
            var r = ToWinRect(item.Bounds);
            if (item.SwatchInk is { } ink)
            {
                var swatchBrush = CreateSolidBrush(ScreenDrawMetrics.InkColorRef(ink));
                if (swatchBrush != 0)
                {
                    _ = FillRect(hdc, &r, swatchBrush);
                    _ = DeleteObject(swatchBrush);
                }
                if (_model.Ink == ink)
                {
                    _ = FrameRect(hdc, &r, _borderBrush);
                }
            }
            else
            {
                var bg = item.IsSelected ? _activeSurfaceBrush : _surfaceBrush;
                _ = FillRect(hdc, &r, bg);
                _ = FrameRect(hdc, &r, _borderBrush);
                DrawCenteredText(hdc, &r, item.Label, ScreenDrawMetrics.PrimaryColorRef);
            }
        }

        _ = SelectObject(hdc, oldFont);
    }

    private readonly record struct ToolbarItem(
        DrawRect Bounds,
        string Label,
        bool IsSelected,
        DrawInk? SwatchInk,
        Action<Win32ScreenDrawOverlay> OnClick);

    private ToolbarItem[] BuildToolbarItems(DrawRect bar)
    {
        var y = bar.Y + 8;
        var h = bar.Height - 16;
        var x = bar.X + 10;

        DrawRect Next(int w)
        {
            var rect = new DrawRect(x, y, w, h);
            x += w + 6;
            return rect;
        }

        return
        [
            new(Next(52), "Pen", _model.Tool == DrawTool.Freehand, null, o => o.SelectTool(DrawTool.Freehand)),
            new(Next(58), "Arrow", _model.Tool == DrawTool.Arrow, null, o => o.SelectTool(DrawTool.Arrow)),
            new(Next(46), "Box", _model.Tool == DrawTool.Rectangle, null, o => o.SelectTool(DrawTool.Rectangle)),
            new(Next(74), "Highlight", _model.Tool == DrawTool.Highlight, null, o => o.SelectTool(DrawTool.Highlight)),
            new(Next(24), "", _model.Ink == DrawInk.Champagne, DrawInk.Champagne, o => o.SelectInk(DrawInk.Champagne)),
            new(Next(24), "", _model.Ink == DrawInk.Amber, DrawInk.Amber, o => o.SelectInk(DrawInk.Amber)),
            new(Next(24), "", _model.Ink == DrawInk.Crimson, DrawInk.Crimson, o => o.SelectInk(DrawInk.Crimson)),
            new(Next(24), "", _model.Ink == DrawInk.Emerald, DrawInk.Emerald, o => o.SelectInk(DrawInk.Emerald)),
            new(Next(56), "Undo", false, null, o => o.Undo()),
            new(Next(56), "Clear", false, null, o => o.Clear()),
            new(Next(86), "Done (Esc)", false, null, o => o._model.Dismiss(o)),
        ];
    }

    private void SelectTool(DrawTool tool)
    {
        _model.SelectTool(tool, this);
        _setStatus(_model.FormatSummary());
    }

    private void SelectInk(DrawInk ink)
    {
        _model.SelectInk(ink, this);
        _setStatus(_model.FormatSummary());
    }

    private void Undo()
    {
        _ = _model.Undo(this);
        _setStatus(_model.FormatSummary());
    }

    private void Clear()
    {
        _model.Clear(this);
        _setStatus(_model.FormatSummary());
    }

    private bool HandleToolbarClick(int px, int py)
    {
        var bar = ScreenDrawModel.ToolbarBounds(VirtualScreenBounds(), PrimaryScreenBounds());
        if (!bar.Contains(px, py))
        {
            return false;
        }
        foreach (var item in BuildToolbarItems(bar))
        {
            if (item.Bounds.Contains(px, py))
            {
                item.OnClick(this);
                return true;
            }
        }
        return true;
    }

    private static Rect ToWinRect(DrawRect r) =>
        new() { Left = r.X, Top = r.Y, Right = r.Right, Bottom = r.Bottom };

    private static void DrawCenteredText(nint hdc, Rect* rect, string text, uint colorRef)
    {
        _ = SetTextColor(hdc, colorRef);
        fixed (char* ptr = text)
        {
            _ = DrawTextW(hdc, ptr, text.Length, rect, DtCenter | DtVCenter | DtSingleLine);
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
                HbrBackground = _backdropBrush,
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

    private static DrawRect VirtualScreenBounds()
    {
        var x = GetSystemMetrics(SmXVirtualScreen);
        var y = GetSystemMetrics(SmYVirtualScreen);
        var w = Math.Max(1, GetSystemMetrics(SmCxVirtualScreen));
        var h = Math.Max(1, GetSystemMetrics(SmCyVirtualScreen));
        return new DrawRect(x, y, w, h);
    }

    private static DrawRect PrimaryScreenBounds()
    {
        var w = Math.Max(1, GetSystemMetrics(SmCxScreen));
        var h = Math.Max(1, GetSystemMetrics(SmCyScreen));
        return new DrawRect(0, 0, w, h);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint OverlayWndProc(nint hwnd, uint msg, nuint wParam, nint lParam)
    {
        var instance = _activeInstance;
        if (instance is not null && hwnd == instance._overlayHwnd)
        {
            switch (msg)
            {
                case WmEraseBkgnd:
                    return 1;
                case WmPaint:
                    instance.Paint(hwnd);
                    return 0;
                case WmKeyDown:
                    var vk = (int)wParam;
                    if (vk == VkEscape)
                    {
                        instance._model.Dismiss(instance);
                        return 0;
                    }
                    if (vk == VkZ && (GetKeyState(VkControl) & 0x8000) != 0)
                    {
                        instance.Undo();
                        return 0;
                    }
                    if (vk == VkC)
                    {
                        instance.Clear();
                        return 0;
                    }
                    if (vk is >= Vk1 and <= Vk4)
                    {
                        instance.SelectTool((DrawTool)(vk - Vk1));
                        return 0;
                    }
                    break;
                case WmLButtonDown:
                    var lx = (short)(lParam.ToInt64() & 0xFFFF);
                    var ly = (short)((lParam.ToInt64() >> 16) & 0xFFFF);
                    if (instance.HandleToolbarClick(lx, ly))
                    {
                        return 0;
                    }
                    instance._drawing = true;
                    _ = SetCapture(hwnd);
                    instance._model.BeginStroke(new DrawPoint(lx, ly), instance);
                    return 0;
                case WmMouseMove:
                    if (instance._drawing)
                    {
                        var mx = (short)(lParam.ToInt64() & 0xFFFF);
                        var my = (short)((lParam.ToInt64() >> 16) & 0xFFFF);
                        instance._model.ExtendStroke(new DrawPoint(mx, my), instance);
                    }
                    return 0;
                case WmLButtonUp:
                    if (instance._drawing)
                    {
                        instance._drawing = false;
                        _ = ReleaseCapture();
                        instance._model.EndStroke(instance);
                        instance._setStatus(instance._model.FormatSummary());
                    }
                    return 0;
                case WmCaptureChanged:
                    if (instance._drawing)
                    {
                        instance._drawing = false;
                        instance._model.EndStroke(instance);
                    }
                    return 0;
                case WmRButtonDown:
                    instance.Undo();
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

    [LibraryImport("kernel32.dll", SetLastError = true)]
    private static partial nint GetModuleHandleW(char* lpModuleName);

    [LibraryImport("user32.dll", SetLastError = true)]
    private static partial ushort RegisterClassExW(WndClassExW* lpwcx);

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
    private static partial bool SetLayeredWindowAttributes(nint hwnd, uint crKey, byte bAlpha, uint dwFlags);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(nint hWnd, nint hWndInsertAfter, int x, int y, int cx, int cy, uint uFlags);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetForegroundWindow(nint hWnd);

    [LibraryImport("user32.dll")]
    private static partial nint SetCapture(nint hWnd);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool ReleaseCapture();

    [LibraryImport("user32.dll")]
    private static partial short GetKeyState(int nVirtKey);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool InvalidateRect(nint hWnd, Rect* lpRect, [MarshalAs(UnmanagedType.Bool)] bool erase);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetClientRect(nint hWnd, Rect* lpRect);

    [LibraryImport("user32.dll")]
    private static partial nint BeginPaint(nint hWnd, PaintStruct* lpPaint);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool EndPaint(nint hWnd, PaintStruct* lpPaint);

    [LibraryImport("user32.dll")]
    private static partial int FillRect(nint hDC, Rect* lprc, nint hbr);

    [LibraryImport("user32.dll")]
    private static partial int FrameRect(nint hDC, Rect* lprc, nint hbr);

    [LibraryImport("user32.dll")]
    private static partial int DrawTextW(nint hdc, char* lpchText, int cchText, Rect* lprc, uint format);

    [LibraryImport("user32.dll")]
    private static partial int GetSystemMetrics(int nIndex);

    [LibraryImport("user32.dll")]
    private static partial nint DefWindowProcW(nint hWnd, uint msg, nuint wParam, nint lParam);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateSolidBrush(uint color);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreatePen(int iStyle, int cWidth, uint color);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteObject(nint ho);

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
    private static partial bool MoveToEx(nint hdc, int x, int y, nint lppt);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool LineTo(nint hdc, int x, int y);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool Polyline(nint hdc, Point* apt, int cpt);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool Rectangle(nint hdc, int left, int top, int right, int bottom);
}
