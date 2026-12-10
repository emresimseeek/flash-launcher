using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.App.Platform;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Accessibility;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// NativeAOT Win32 low-level keyboard hook and bottom-center click-through Space Black Matte keystroke capsule HUD.
/// The hook runs on its own thread and only posts each key to the HUD window; the model, the window and the
/// painting stay on the UI thread. Zero hooks, timers, windows, or CPU usage when disabled.
/// </summary>
internal sealed unsafe partial class Win32KeyVisualizerOverlay : IKeyVisualizerDriver, IDisposable
{
    private const string WindowClassName = "FlashKeyVisualizerHudWindow";
    private const uint KeyMessage = PInvoke.WM_APP + 1;
    private const uint ClassExists = 1410;
    private const nuint TimerId = 1;
    private const SET_WINDOW_POS_FLAGS HideFlags =
        SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER
        | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_HIDEWINDOW;
    private static readonly HWND _hwndTopMost = new((void*)-1);

    // Read by the hook and the focus events on the hook thread, written on the UI thread.
    private static readonly KeyVisualizerFocusGuard _guard = new();
    private static nint _target;

    private static Win32KeyVisualizerOverlay? _activeInstance;
    private static bool _classRegistered;

    // Owned by the hook thread: installed in its set-up, removed in its tear-down.
    private static HWINEVENTHOOK _focusEvents;
    private static HWINEVENTHOOK _foregroundEvents;

    private readonly KeyVisualizerModel _model = new();
    private readonly IFocusedFieldProbe _probe;
    private KeyboardHookThread? _hookThread;
    private HWND _overlayHwnd;
    private HBRUSH _bgBrush;
    private HBRUSH _capsuleBrush;
    private HBRUSH _borderBrush;
    private bool _timerActive;
    private bool _disposed;

    public Win32KeyVisualizerOverlay(IFocusedFieldProbe probe)
    {
        _probe = probe;
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>True while the visualizer hook is active.</summary>
    public bool IsEnabled => _model.IsEnabled;

    /// <summary>Toggles the privacy-first keystroke visualizer on or off.</summary>
    public bool Toggle() => _model.Toggle(this);

    /// <summary>Switches between ShortcutsOnly and AllKeys capture modes.</summary>
    public KeyVisualizerMode ToggleMode() => _model.ToggleMode(this);

    /// <inheritdoc />
    public bool StartHook()
    {
        if (_disposed)
        {
            return false;
        }
        if (_hookThread is not null)
        {
            return true;
        }
        return OverlayStartup.Run(StopHook, CreateBrushes, CreateHudWindow, StartTimer, StartHookThread);
    }

    private bool CreateBrushes()
    {
        _bgBrush = PInvoke.CreateSolidBrush(new COLORREF(KeyVisualizerMetrics.BgColorRef));
        _capsuleBrush = PInvoke.CreateSolidBrush(new COLORREF(KeyVisualizerMetrics.CapsuleBgColorRef));
        _borderBrush = PInvoke.CreateSolidBrush(new COLORREF(KeyVisualizerMetrics.BorderColorRef));
        return !_bgBrush.IsNull && !_capsuleBrush.IsNull && !_borderBrush.IsNull;
    }

    private bool CreateHudWindow()
    {
        if (!EnsureWindowClass())
        {
            return false;
        }
        var bounds = KeyVisualizerModel.BottomCenterBounds(PrimaryScreenBounds());
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* cls = WindowClassName)
        {
            _overlayHwnd = PInvoke.CreateWindowEx(
                WINDOW_EX_STYLE.WS_EX_LAYERED | WINDOW_EX_STYLE.WS_EX_TRANSPARENT | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW
                    | WINDOW_EX_STYLE.WS_EX_NOACTIVATE | WINDOW_EX_STYLE.WS_EX_TOPMOST,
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
        _ = PInvoke.SetLayeredWindowAttributes(
            _overlayHwnd, new COLORREF(0), KeyVisualizerMetrics.OverlayAlphaByte, LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_ALPHA);
        _activeInstance = this;
        return true;
    }

    private bool StartTimer()
    {
        _timerActive = PInvoke.SetTimer(_overlayHwnd, TimerId, KeyVisualizerMetrics.TickIntervalMs, null) != 0;
        return _timerActive;
    }

    private bool StartHookThread()
    {
        Volatile.Write(ref _target, (nint)_overlayHwnd.Value);
        _guard.Start(_probe);
        _hookThread = KeyboardHookThread.Start(
            "key visualizer hook",
            &LowLevelKeyboardProc,
            setUp: WatchFocus,
            tearDown: UnwatchFocus);
        return _hookThread is not null;
    }

    /// <inheritdoc />
    public void RefreshHud()
    {
        if (_disposed || _overlayHwnd.IsNull || !PInvoke.IsWindow(_overlayHwnd))
        {
            return;
        }
        if (!_model.HasVisibleContent)
        {
            _ = PInvoke.SetWindowPos(_overlayHwnd, HWND.Null, 0, 0, 0, 0, HideFlags);
            return;
        }
        var bounds = KeyVisualizerModel.BottomCenterBounds(PrimaryScreenBounds());
        _ = PInvoke.SetWindowPos(
            _overlayHwnd,
            _hwndTopMost,
            bounds.X,
            bounds.Y,
            bounds.Width,
            bounds.Height,
            SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_SHOWWINDOW);
        _ = PInvoke.InvalidateRect(_overlayHwnd, (RECT*)null, false);
    }

    /// <inheritdoc />
    public void StopHook()
    {
        // The hook goes first, so no key is posted to a window that is about to go.
        _hookThread?.Dispose();
        _hookThread = null;
        _guard.Stop();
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
        foreach (var brush in new[] { _bgBrush, _capsuleBrush, _borderBrush })
        {
            if (!brush.IsNull)
            {
                _ = PInvoke.DeleteObject(brush);
            }
        }
        _bgBrush = default;
        _capsuleBrush = default;
        _borderBrush = default;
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

            if (_model.IsProtectedActive)
            {
                DrawCenteredText(hdc, &client, "[Protected]", KeyVisualizerMetrics.ShieldTextColorRef);
            }
            else if (_model.Capsules.Count > 0)
            {
                var count = _model.Capsules.Count;
                const int gap = 8;
                const int pad = 8;
                var totalW = (client.right - client.left) - (pad * 2);
                var slotW = Math.Max(60, (totalW - (gap * (count - 1))) / count);
                for (var i = 0; i < count; i++)
                {
                    var left = pad + (i * (slotW + gap));
                    var capRect = new RECT
                    {
                        left = left,
                        top = pad,
                        right = Math.Min(client.right - pad, left + slotW),
                        bottom = client.bottom - pad,
                    };
                    _ = PInvoke.FillRect(hdc, &capRect, _capsuleBrush);
                    _ = PInvoke.FrameRect(hdc, &capRect, _borderBrush);
                    DrawCenteredText(hdc, &capRect, _model.Capsules[i].FormatDisplay(), KeyVisualizerMetrics.PrimaryTextColorRef);
                }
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
    // outlive the brushes deleted on stop.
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

    private static KeyVisualizerBounds PrimaryScreenBounds() =>
        new(
            0,
            0,
            Math.Max(640, PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CXSCREEN)),
            Math.Max(480, PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CYSCREEN)));

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;

    private static bool IsDown(VIRTUAL_KEY vk) => (PInvoke.GetAsyncKeyState((int)vk) & 0x8000) != 0;

    // Read in the hook, for the keys pressed before this one: by the time the HUD's thread takes the
    // message they may be up again. Asking the system each time also cannot drift the way counting
    // presses would when a release goes to the secure desktop.
    private static HeldModifiers HeldNow()
    {
        var held = HeldModifiers.None;
        if (IsDown(VIRTUAL_KEY.VK_LCONTROL))
        {
            held |= HeldModifiers.LeftCtrl;
        }
        if (IsDown(VIRTUAL_KEY.VK_RCONTROL))
        {
            held |= HeldModifiers.RightCtrl;
        }
        if (IsDown(VIRTUAL_KEY.VK_LMENU))
        {
            held |= HeldModifiers.LeftAlt;
        }
        if (IsDown(VIRTUAL_KEY.VK_RMENU))
        {
            held |= HeldModifiers.RightAlt;
        }
        if (IsDown(VIRTUAL_KEY.VK_SHIFT))
        {
            held |= HeldModifiers.Shift;
        }
        if (IsDown(VIRTUAL_KEY.VK_LWIN) || IsDown(VIRTUAL_KEY.VK_RWIN))
        {
            held |= HeldModifiers.Win;
        }
        return held;
    }

    private static bool WatchFocus()
    {
        _focusEvents = PInvoke.SetWinEventHook(
            PInvoke.EVENT_OBJECT_FOCUS, PInvoke.EVENT_OBJECT_FOCUS, HMODULE.Null, &OnFocusEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        _foregroundEvents = PInvoke.SetWinEventHook(
            PInvoke.EVENT_SYSTEM_FOREGROUND, PInvoke.EVENT_SYSTEM_FOREGROUND, HMODULE.Null, &OnFocusEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT);
        // Without focus events the shield would keep an old answer, so the visualizer does not start.
        return !_focusEvents.IsNull && !_foregroundEvents.IsNull;
    }

    private static void UnwatchFocus()
    {
        if (!_focusEvents.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_focusEvents);
            _focusEvents = default;
        }
        if (!_foregroundEvents.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_foregroundEvents);
            _foregroundEvents = default;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnFocusEvent(
        HWINEVENTHOOK hook, uint eventId, HWND hwnd, int objectId, int childId, uint threadId, uint timeMs)
    {
        try
        {
            _guard.FocusChanged();
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call; the shield stays as it was set, unknown.
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT LowLevelKeyboardProc(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0)
        {
            try
            {
                var target = Volatile.Read(ref _target);
                if (target != 0 && (wParam.Value == PInvoke.WM_KEYDOWN || wParam.Value == PInvoke.WM_SYSKEYDOWN))
                {
                    var info = (KBDLLHOOKSTRUCT*)lParam.Value;
                    var packed = KeyVisualizerKeys.Pack(HeldNow(), _guard.IsProtected);
                    _ = PInvoke.PostMessage(new HWND((void*)target), KeyMessage, new WPARAM(info->vkCode), new LPARAM((nint)packed));
                }
            }
            catch (Exception)
            {
                // Nothing may cross back into the system's call; the key still goes on.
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
            if (instance is not null && !instance._disposed && instance.Handle(hwnd, msg, wParam, lParam) is { } handled)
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

    private LRESULT? Handle(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        switch (msg)
        {
            case KeyMessage:
                var (held, isProtected) = KeyVisualizerKeys.Unpack((uint)lParam.Value);
                if (KeyVisualizerKeys.Decode((uint)wParam.Value, held) is { } input)
                {
                    _ = _model.RecordKey(input, isProtected, NowMs(), this);
                }
                return default(LRESULT);
            case PInvoke.WM_TIMER when wParam.Value == TimerId:
                _ = _model.PruneExpired(NowMs(), this);
                return default(LRESULT);
            case PInvoke.WM_PAINT:
                Paint(hwnd);
                return default(LRESULT);
            default:
                return null;
        }
    }
}
