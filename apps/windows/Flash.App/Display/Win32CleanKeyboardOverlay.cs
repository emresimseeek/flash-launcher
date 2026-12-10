using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.App.Platform;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT Win32 low-level keyboard cleaning blocker with centered Space Black Matte overlay,
/// mandatory auto-unlock timeout, and 1.5s mouse hold-to-unlock. Zero hooks, timers, or windows when unlocked.
/// The hook and a deadline timer run on their own thread and decide from a lock-free gate, so the lock ends
/// on time even while the UI thread is busy; the model, the overlay and its painting stay on the UI thread.
/// </summary>
internal sealed unsafe partial class Win32CleanKeyboardOverlay : ICleanKeyboardDriver, IDisposable
{
    private const string WindowClassName = "FlashCleanKeyboardOverlayWindow";
    private const uint BlockedMessage = PInvoke.WM_APP + 1;
    private const uint ExpiredMessage = PInvoke.WM_APP + 2;
    private const uint ClassExists = 1410;
    private const nuint TimerId = 1;
    private static readonly HWND _hwndTopMost = new((void*)-1);

    // Read by the hook and the deadline timer on the hook thread, written on the UI thread.
    private static readonly CleanKeyboardGate _gate = new();
    private static nint _target;

    private static Win32CleanKeyboardOverlay? _activeInstance;
    private static bool _classRegistered;

    private readonly CleanKeyboardModel _model = new();
    private readonly Action<string?> _setStatus;
    private KeyboardHookThread? _hookThread;
    private HWND _overlayHwnd;
    private HBRUSH _bgBrush;
    private HBRUSH _surfaceBrush;
    private HBRUSH _borderBrush;
    private HBRUSH _progressBrush;
    private bool _timerActive;
    private bool _disposed;

    public Win32CleanKeyboardOverlay(Action<string?> setStatus)
    {
        _setStatus = setStatus;
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while keyboard input is locked.</summary>
    public bool IsLocked => _model.IsLocked;

    /// <summary>Toggles Clean Keyboard Lock with the specified timeout in seconds.</summary>
    public bool Toggle(int durationSeconds)
    {
        var locked = _model.Toggle(durationSeconds, NowMs(), this);
        _setStatus(_model.FormatSummary());
        return locked;
    }

    /// <summary>Engages Clean Keyboard Lock for the specified duration in seconds.</summary>
    public bool Engage(int durationSeconds)
    {
        var locked = _model.Engage(durationSeconds, NowMs(), this);
        _setStatus(_model.FormatSummary());
        return locked;
    }

    /// <inheritdoc />
    public bool EngageHook(long deadlineMs)
    {
        if (_disposed)
        {
            return false;
        }
        if (_hookThread is not null)
        {
            _gate.Arm(deadlineMs);
            return true;
        }
        // The window timer, the hook thread's own deadline timer and the hook all come up, or none stays.
        if (!OverlayStartup.Run(ReleaseHook, CreateBrushes, CreateOverlayWindow, StartTimer, StartHookThread))
        {
            return false;
        }
        _gate.Arm(deadlineMs);
        var rect = CleanKeyboardModel.CenteredBounds(PrimaryScreenBounds());
        _ = PInvoke.SetWindowPos(
            _overlayHwnd, _hwndTopMost, rect.X, rect.Y, rect.Width, rect.Height, SET_WINDOW_POS_FLAGS.SWP_SHOWWINDOW);
        _ = PInvoke.SetForegroundWindow(_overlayHwnd);
        return true;
    }

    private bool CreateBrushes()
    {
        _bgBrush = PInvoke.CreateSolidBrush(new COLORREF(CleanKeyboardMetrics.BgColorRef));
        _surfaceBrush = PInvoke.CreateSolidBrush(new COLORREF(CleanKeyboardMetrics.SurfaceColorRef));
        _borderBrush = PInvoke.CreateSolidBrush(new COLORREF(CleanKeyboardMetrics.BorderColorRef));
        _progressBrush = PInvoke.CreateSolidBrush(new COLORREF(CleanKeyboardMetrics.PrimaryColorRef));
        return !_bgBrush.IsNull && !_surfaceBrush.IsNull && !_borderBrush.IsNull && !_progressBrush.IsNull;
    }

    private bool CreateOverlayWindow()
    {
        if (!EnsureWindowClass())
        {
            return false;
        }
        var bounds = CleanKeyboardModel.CenteredBounds(PrimaryScreenBounds());
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* cls = WindowClassName)
        {
            _overlayHwnd = PInvoke.CreateWindowEx(
                WINDOW_EX_STYLE.WS_EX_TOPMOST | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW,
                new PCWSTR(cls),
                default,
                WINDOW_STYLE.WS_POPUP,
                bounds.X,
                bounds.Y,
                bounds.Width,
                bounds.Height,
                HWND.Null,
                HMENU.Null,
                (HINSTANCE)module.Value,
                null);
        }
        if (_overlayHwnd.IsNull)
        {
            return false;
        }
        _activeInstance = this;
        return true;
    }

    private bool StartTimer()
    {
        _timerActive = PInvoke.SetTimer(_overlayHwnd, TimerId, CleanKeyboardMetrics.TickIntervalMs, null) != 0;
        return _timerActive;
    }

    private bool StartHookThread()
    {
        Volatile.Write(ref _target, (nint)_overlayHwnd.Value);
        _hookThread = KeyboardHookThread.Start(
            "clean keyboard hook",
            &LowLevelKeyboardBlocker,
            CleanKeyboardMetrics.TickIntervalMs,
            OnHookTick);
        return _hookThread is not null;
    }

    /// <inheritdoc />
    public void RefreshOverlay()
    {
        if (!_disposed && !_overlayHwnd.IsNull && PInvoke.IsWindow(_overlayHwnd))
        {
            _ = PInvoke.InvalidateRect(_overlayHwnd, (RECT*)null, false);
        }
    }

    /// <inheritdoc />
    public void ReleaseHook()
    {
        // Keys flow again before anything else is torn down.
        _gate.Disarm();
        _hookThread?.Dispose();
        _hookThread = null;
        Volatile.Write(ref _target, 0);
        var hwnd = _overlayHwnd;
        _overlayHwnd = HWND.Null;
        if (!hwnd.IsNull && PInvoke.IsWindow(hwnd))
        {
            if (_timerActive)
            {
                _ = PInvoke.KillTimer(hwnd, TimerId);
            }
            _ = PInvoke.DestroyWindow(hwnd);
        }
        _timerActive = false;
        if (ReferenceEquals(_activeInstance, this))
        {
            _activeInstance = null;
        }
        ReleaseBrushes();
        if (!_disposed)
        {
            _setStatus("Clean Keyboard · Unlocked");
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

    private void ReleaseBrushes()
    {
        foreach (var brush in new[] { _bgBrush, _surfaceBrush, _borderBrush, _progressBrush })
        {
            if (!brush.IsNull)
            {
                _ = PInvoke.DeleteObject(brush);
            }
        }
        _bgBrush = default;
        _surfaceBrush = default;
        _borderBrush = default;
        _progressBrush = default;
    }

    private void Paint(HWND hwnd)
    {
        PAINTSTRUCT ps;
        var hdc = PInvoke.BeginPaint(hwnd, &ps);
        if (hdc.IsNull)
        {
            return;
        }
        try
        {
            RECT client;
            if (!PInvoke.GetClientRect(hwnd, &client))
            {
                return;
            }
            _ = PInvoke.FillRect(hdc, &client, _bgBrush);
            _ = PInvoke.FrameRect(hdc, &client, _borderBrush);

            var oldFont = PInvoke.SelectObject(hdc, PInvoke.GetStockObject(GET_STOCK_OBJECT_FLAGS.DEFAULT_GUI_FONT));
            _ = PInvoke.SetBkMode(hdc, BACKGROUND_MODE.TRANSPARENT);

            var titleRect = new RECT { left = 16, top = 18, right = client.right - 16, bottom = 44 };
            DrawCenteredText(hdc, &titleRect, "Clean Keyboard Mode Active", CleanKeyboardMetrics.PrimaryColorRef);

            var timerRect = new RECT { left = 16, top = 48, right = client.right - 16, bottom = 82 };
            var timerLine = $"{CleanKeyboardModel.FormatCountdown(_model.RemainingMs)} remaining  ·  {_model.BlockedKeyCount} keys blocked";
            DrawCenteredText(hdc, &timerRect, timerLine, CleanKeyboardMetrics.SecondaryColorRef);

            var buttonRect = new RECT { left = 32, top = 104, right = client.right - 32, bottom = 152 };
            _ = PInvoke.FillRect(hdc, &buttonRect, _surfaceBrush);
            _ = PInvoke.FrameRect(hdc, &buttonRect, _borderBrush);
            var btnText = _model.IsHoldingUnlock ? "Keep Holding to Unlock..." : "Hold 1.5s to Unlock";
            DrawCenteredText(hdc, &buttonRect, btnText, CleanKeyboardMetrics.PrimaryColorRef);

            var trackRect = new RECT { left = 32, top = 162, right = client.right - 32, bottom = 170 };
            _ = PInvoke.FillRect(hdc, &trackRect, _surfaceBrush);
            if (_model.HoldProgress01 > 0.0)
            {
                var fillW = (int)Math.Round((trackRect.right - trackRect.left) * _model.HoldProgress01);
                var fillRect = new RECT
                {
                    left = trackRect.left,
                    top = trackRect.top,
                    right = Math.Min(trackRect.right, trackRect.left + fillW),
                    bottom = trackRect.bottom,
                };
                _ = PInvoke.FillRect(hdc, &fillRect, _progressBrush);
            }

            _ = PInvoke.SelectObject(hdc, oldFont);
        }
        finally
        {
            _ = PInvoke.EndPaint(hwnd, &ps);
        }
    }

    private static void DrawCenteredText(HDC hdc, RECT* rect, string text, uint colorRef)
    {
        _ = PInvoke.SetTextColor(hdc, new COLORREF(colorRef));
        fixed (char* ptr = text)
        {
            _ = PInvoke.DrawText(
                hdc,
                new PWSTR(ptr),
                text.Length,
                rect,
                DRAW_TEXT_FORMAT.DT_CENTER | DRAW_TEXT_FORMAT.DT_VCENTER | DRAW_TEXT_FORMAT.DT_SINGLELINE);
        }
    }

    // The class has no background brush: the overlay paints its own background, and a class brush would
    // outlive the brushes deleted on release.
    private static bool EnsureWindowClass()
    {
        if (_classRegistered)
        {
            return true;
        }
        fixed (char* cls = WindowClassName)
        {
            var wc = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &OverlayWndProc,
                hInstance = (HINSTANCE)PInvoke.GetModuleHandle((PCWSTR)null).Value,
                lpszClassName = new PCWSTR(cls),
            };
            var atom = PInvoke.RegisterClassEx(&wc);
            _classRegistered = atom != 0 || Marshal.GetLastPInvokeError() == ClassExists;
            return _classRegistered;
        }
    }

    private static CleanKeyboardBounds PrimaryScreenBounds() =>
        new(
            0,
            0,
            Math.Max(640, PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CXSCREEN)),
            Math.Max(480, PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CYSCREEN)));

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;

    private static void PostToOverlay(uint message)
    {
        var target = Volatile.Read(ref _target);
        if (target != 0)
        {
            _ = PInvoke.PostMessage(new HWND((void*)target), message, default, default);
        }
    }

    // Runs on the hook thread: with no key pressed and the UI thread stalled, this is what opens the gate
    // at the deadline.
    private static void OnHookTick()
    {
        if (_gate.Expire(NowMs()))
        {
            PostToOverlay(ExpiredMessage);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT LowLevelKeyboardBlocker(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0)
        {
            try
            {
                var info = (KBDLLHOOKSTRUCT*)lParam.Value;
                var isKeyUp = (info->flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_UP) != 0;
                switch (_gate.Decide(isKeyUp, NowMs()))
                {
                    case CleanKeyboardKeyAction.Swallow:
                        // Counted on the UI thread; no key identity crosses over.
                        PostToOverlay(BlockedMessage);
                        return new LRESULT(1);
                    case CleanKeyboardKeyAction.PassExpired:
                        PostToOverlay(ExpiredMessage);
                        break;
                }
            }
            catch (Exception)
            {
                // Nothing may cross back into the system's call; the key goes on.
            }
        }
        return PInvoke.CallNextHookEx(HHOOK.Null, code, wParam, lParam);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT OverlayWndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        try
        {
            var instance = _activeInstance;
            if (instance is not null && !instance._disposed && instance.Handle(hwnd, msg, wParam) is { } handled)
            {
                return handled;
            }
            if (msg == PInvoke.WM_ERASEBKGND)
            {
                return new LRESULT(1);
            }
            return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call.
            return default;
        }
    }

    private LRESULT? Handle(HWND hwnd, uint msg, WPARAM wParam)
    {
        switch (msg)
        {
            case BlockedMessage:
                _model.RecordBlockedKey(this);
                return default(LRESULT);
            case ExpiredMessage:
                _model.Tick(NowMs(), this);
                return default(LRESULT);
            case PInvoke.WM_TIMER when wParam.Value == TimerId:
                _model.Tick(NowMs(), this);
                return default(LRESULT);
            case PInvoke.WM_PAINT:
                Paint(hwnd);
                return default(LRESULT);
            case PInvoke.WM_LBUTTONDOWN:
                _ = PInvoke.SetCapture(hwnd);
                _model.BeginHoldUnlock(NowMs(), this);
                return default(LRESULT);
            case PInvoke.WM_LBUTTONUP:
                _ = PInvoke.ReleaseCapture();
                _model.CancelHoldUnlock(this);
                return default(LRESULT);
            case PInvoke.WM_CAPTURECHANGED:
                _model.CancelHoldUnlock(this);
                return default(LRESULT);
            default:
                return null;
        }
    }
}
