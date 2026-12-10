using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT Win32 multi-monitor translucent Space Black Matte Calm Break &amp; Guided Breathing Curtain.
/// Esc or Skip closes immediately; zero timers, windows, or CPU while inactive.
/// </summary>
internal sealed unsafe partial class Win32BreakCurtainOverlay : IBreakCurtainDriver, IDisposable
{
    private const string WindowClassName = "FlashBreakCurtainOverlayWindow";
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
    private const uint WmTimer = 0x0113u;
    private const int VkEscape = 0x1B;
    private const int TransparentBkMode = 1;
    private const int DefaultGuiFont = 17;
    private const int SmCxScreen = 0;
    private const int SmCyScreen = 1;
    private const int SmXVirtualScreen = 76;
    private const int SmYVirtualScreen = 77;
    private const int SmCxVirtualScreen = 78;
    private const int SmCyVirtualScreen = 79;
    private const uint DtCenter = 0x00000001u;
    private const uint DtVCenter = 0x00000004u;
    private const uint DtSingleLine = 0x00000020u;
    private static readonly nuint _timerId = 1;
    private static readonly nint _hwndTopMost = new(-1);

    private static Win32BreakCurtainOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly BreakCurtainModel _model = new();
    private readonly Action<string?> _setStatus;
    private nint _overlayHwnd;
    private nint _backdropBrush;
    private nint _cardBrush;
    private nint _surfaceBrush;
    private nint _borderBrush;
    private nint _accentBrush;
    private bool _timerActive;
    private bool _disposed;

    public Win32BreakCurtainOverlay(Action<string?> setStatus)
    {
        _setStatus = setStatus;
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the break curtain is visible.</summary>
    public bool IsActive => _model.IsActive;

    /// <summary>Toggles the Calm Break curtain using the given preset.</summary>
    public bool Toggle(BreakCurtainPreset preset)
    {
        var active = _model.Toggle(preset, NowMs(), this);
        _setStatus(_model.FormatSummary());
        return active;
    }

    /// <summary>Starts the Calm Break curtain with the given preset.</summary>
    public bool Start(BreakCurtainPreset preset)
    {
        var active = _model.Start(preset, NowMs(), this);
        _setStatus(_model.FormatSummary());
        return active;
    }

    /// <inheritdoc />
    public bool ShowCurtain()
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
        _ = SetLayeredWindowAttributes(_overlayHwnd, 0, BreakCurtainMetrics.CurtainAlphaByte, LwaAlpha);
        _ = SetWindowPos(
            _overlayHwnd,
            _hwndTopMost,
            virtualRect.X,
            virtualRect.Y,
            virtualRect.Width,
            virtualRect.Height,
            SwpShowWindow);
        _ = SetForegroundWindow(_overlayHwnd);

        if (!_timerActive)
        {
            _timerActive = SetTimer(_overlayHwnd, _timerId, BreakCurtainMetrics.TickIntervalMs, 0) != 0;
        }
        return true;
    }

    /// <inheritdoc />
    public void RefreshCurtain()
    {
        if (!_disposed && _overlayHwnd != 0 && IsWindow(_overlayHwnd))
        {
            _ = InvalidateRect(_overlayHwnd, null, erase: false);
        }
    }

    /// <inheritdoc />
    public void HideCurtain()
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
        ReleaseBrushes();
        if (!_disposed)
        {
            _setStatus(_model.FormatSummary());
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
            _backdropBrush = CreateSolidBrush(BreakCurtainMetrics.BackdropColorRef);
        }
        if (_cardBrush == 0)
        {
            _cardBrush = CreateSolidBrush(BreakCurtainMetrics.CardBgColorRef);
        }
        if (_surfaceBrush == 0)
        {
            _surfaceBrush = CreateSolidBrush(BreakCurtainMetrics.SurfaceColorRef);
        }
        if (_borderBrush == 0)
        {
            _borderBrush = CreateSolidBrush(BreakCurtainMetrics.BorderColorRef);
        }
        if (_accentBrush == 0)
        {
            _accentBrush = CreateSolidBrush(BreakCurtainMetrics.BreathAccentColorRef);
        }
    }

    private void ReleaseBrushes()
    {
        ReleaseBrush(ref _backdropBrush);
        ReleaseBrush(ref _cardBrush);
        ReleaseBrush(ref _surfaceBrush);
        ReleaseBrush(ref _borderBrush);
        ReleaseBrush(ref _accentBrush);
    }

    private static void ReleaseBrush(ref nint brush)
    {
        if (brush != 0)
        {
            _ = DeleteObject(brush);
            brush = 0;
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

            var card = BreakCurtainModel.PrimaryCardBounds(VirtualScreenBounds(), PrimaryScreenBounds());
            var cardRect = ToWinRect(card);
            _ = FillRect(hdc, &cardRect, _cardBrush);
            _ = FrameRect(hdc, &cardRect, _borderBrush);

            var oldFont = SelectObject(hdc, GetStockObject(DefaultGuiFont));
            _ = SetBkMode(hdc, TransparentBkMode);

            var titleRect = new Rect { Left = card.X + 24, Top = card.Y + 20, Right = card.Right - 24, Bottom = card.Y + 46 };
            DrawCenteredText(hdc, &titleRect, $"Calm Break  \u00B7  {BreakCurtainModel.PresetTitle(_model.Preset)}", BreakCurtainMetrics.PrimaryColorRef);

            var promptRect = new Rect { Left = card.X + 24, Top = card.Y + 48, Right = card.Right - 24, Bottom = card.Y + 74 };
            DrawCenteredText(hdc, &promptRect, _model.Prompt, BreakCurtainMetrics.SecondaryColorRef);

            var breath = _model.Breathing;
            var phaseRect = new Rect { Left = card.X + 24, Top = card.Y + 90, Right = card.Right - 24, Bottom = card.Y + 118 };
            DrawCenteredText(hdc, &phaseRect, BreakCurtainModel.BreathCue(breath.Phase), BreakCurtainMetrics.BreathAccentColorRef);

            var breathTrack = new Rect { Left = card.X + 48, Top = card.Y + 124, Right = card.Right - 48, Bottom = card.Y + 136 };
            _ = FillRect(hdc, &breathTrack, _surfaceBrush);
            var breathFillFactor = breath.Phase switch
            {
                BreathPhase.Inhale => breath.PhaseProgress01,
                BreathPhase.Hold => 1.0,
                BreathPhase.Exhale => 1.0 - breath.PhaseProgress01,
                _ => 0.08,
            };
            var breathW = Math.Max(6, (int)Math.Round((breathTrack.Right - breathTrack.Left) * Math.Clamp(breathFillFactor, 0.0, 1.0)));
            var breathFill = new Rect
            {
                Left = breathTrack.Left,
                Top = breathTrack.Top,
                Right = Math.Min(breathTrack.Right, breathTrack.Left + breathW),
                Bottom = breathTrack.Bottom,
            };
            _ = FillRect(hdc, &breathFill, _accentBrush);

            var countdownRect = new Rect { Left = card.X + 24, Top = card.Y + 154, Right = card.Right - 24, Bottom = card.Y + 194 };
            var countdownText = $"{BreakCurtainModel.FormatCountdown(_model.RemainingMs)} remaining";
            DrawCenteredText(hdc, &countdownRect, countdownText, BreakCurtainMetrics.PrimaryColorRef);

            var progressTrack = new Rect { Left = card.X + 32, Top = card.Y + 206, Right = card.Right - 32, Bottom = card.Y + 214 };
            _ = FillRect(hdc, &progressTrack, _surfaceBrush);
            var totalW = (int)Math.Round((progressTrack.Right - progressTrack.Left) * _model.Progress01);
            if (totalW > 0)
            {
                var totalFill = new Rect
                {
                    Left = progressTrack.Left,
                    Top = progressTrack.Top,
                    Right = Math.Min(progressTrack.Right, progressTrack.Left + totalW),
                    Bottom = progressTrack.Bottom,
                };
                _ = FillRect(hdc, &totalFill, _accentBrush);
            }

            var extendRect = ToWinRect(BreakCurtainModel.ExtendButtonRect(card));
            _ = FillRect(hdc, &extendRect, _surfaceBrush);
            _ = FrameRect(hdc, &extendRect, _borderBrush);
            DrawCenteredText(hdc, &extendRect, "+30s", BreakCurtainMetrics.PrimaryColorRef);

            var skipRect = ToWinRect(BreakCurtainModel.SkipButtonRect(card));
            _ = FillRect(hdc, &skipRect, _surfaceBrush);
            _ = FrameRect(hdc, &skipRect, _borderBrush);
            DrawCenteredText(hdc, &skipRect, "Skip (Esc)", BreakCurtainMetrics.PrimaryColorRef);

            _ = SelectObject(hdc, oldFont);
        }
        _ = EndPaint(hwnd, &ps);
    }

    private static Rect ToWinRect(BreakCurtainRect r) =>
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

    private static BreakCurtainRect VirtualScreenBounds()
    {
        var x = GetSystemMetrics(SmXVirtualScreen);
        var y = GetSystemMetrics(SmYVirtualScreen);
        var w = Math.Max(1, GetSystemMetrics(SmCxVirtualScreen));
        var h = Math.Max(1, GetSystemMetrics(SmCyVirtualScreen));
        return new BreakCurtainRect(x, y, w, h);
    }

    private static BreakCurtainRect PrimaryScreenBounds()
    {
        var w = Math.Max(1, GetSystemMetrics(SmCxScreen));
        var h = Math.Max(1, GetSystemMetrics(SmCyScreen));
        return new BreakCurtainRect(0, 0, w, h);
    }

    private static long NowMs() => Stopwatch.GetTimestamp() * 1000L / Stopwatch.Frequency;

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
                    if ((int)wParam == VkEscape)
                    {
                        instance._model.Skip(instance);
                        return 0;
                    }
                    break;
                case WmLButtonDown:
                    var px = (short)(lParam.ToInt64() & 0xFFFF);
                    var py = (short)((lParam.ToInt64() >> 16) & 0xFFFF);
                    var card = BreakCurtainModel.PrimaryCardBounds(VirtualScreenBounds(), PrimaryScreenBounds());
                    if (BreakCurtainModel.ExtendButtonRect(card).Contains(px, py))
                    {
                        _ = instance._model.Extend(BreakCurtainMetrics.ExtendDeltaSeconds, instance);
                        instance._setStatus(instance._model.FormatSummary());
                        return 0;
                    }
                    if (BreakCurtainModel.SkipButtonRect(card).Contains(px, py))
                    {
                        instance._model.Skip(instance);
                        return 0;
                    }
                    return 0;
                case WmTimer:
                    _ = instance._model.Tick(NowMs(), instance);
                    return 0;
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

    [LibraryImport("user32.dll", SetLastError = true)]
    private static partial nuint SetTimer(nint hWnd, nuint nIDEvent, uint uElapse, nint lpTimerFunc);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool KillTimer(nint hWnd, nuint uIDEvent);

    [LibraryImport("user32.dll")]
    private static partial nint DefWindowProcW(nint hWnd, uint msg, nuint wParam, nint lParam);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateSolidBrush(uint color);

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
}
