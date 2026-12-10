using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Shell;

/// <summary>What the owner window hears; the app reacts on the UI thread, where the window lives.</summary>
internal interface IOwnerEvents
{
    void OnHotkey(int id);
    void OnTrayCallback(uint notification, int anchorX, int anchorY);
    void OnMediaTrayCallback(uint notification, int anchorX, int anchorY);
    void OnTaskbarCreated();
    void OnSettingChanged(string? area);
    void OnSessionChanged(uint code);
    void OnPowerBroadcast(uint code);
    void OnDisplayChanged();
    void OnQuitRequested();
    void OnSessionEnding();
    LRESULT? OnDeviceChange(WPARAM wParam, LPARAM lParam);
}

/// <summary>
/// The hidden top-level window that owns the hotkey and the tray icon. Not message-only: those miss
/// broadcasts, and the tray needs the TaskbarCreated broadcast. It is created on the UI thread, so
/// WinUI's message loop dispatches it and RegisterHotKey accepts it.
/// </summary>
internal sealed unsafe partial class OwnerWindow : IDisposable
{
    /// <summary>The tray icon's callback message, private to this window.</summary>
    public const uint TrayCallbackMessage = PInvoke.WM_USER + 100;

    /// <summary>The notification-area player's callback message, private to this window.</summary>
    public const uint MediaTrayCallbackMessage = PInvoke.WM_USER + 101;

    private const string ClassName = "Flash.Owner";
    private static OwnerWindow? _current;
    private readonly IOwnerEvents _events;
    private readonly uint _taskbarCreated;

    /// <summary>The window handle.</summary>
    public HWND Handle { get; private set; }

    /// <summary>The registered TaskbarCreated message number.</summary>
    public uint TaskbarCreatedMessage => _taskbarCreated;

    public OwnerWindow(IOwnerEvents events)
    {
        _events = events;
        _taskbarCreated = PInvoke.RegisterWindowMessage("TaskbarCreated");
        _current = this;
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* name = ClassName)
        {
            var cls = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &WndProc,
                hInstance = (HINSTANCE)module.Value,
                lpszClassName = name,
            };
            _ = PInvoke.RegisterClassEx(&cls);
            Handle = PInvoke.CreateWindowEx(0, name, name, WINDOW_STYLE.WS_OVERLAPPED, 0, 0, 0, 0,
                HWND.Null, HMENU.Null, (HINSTANCE)module.Value, null);
        }
        if (Handle.IsNull)
        {
            throw new InvalidOperationException($"owner window not created (error {Marshal.GetLastPInvokeError()})");
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (!Handle.IsNull)
        {
            _ = PInvoke.DestroyWindow(Handle);
            Handle = HWND.Null;
        }
        fixed (char* name = ClassName)
        {
            _ = PInvoke.UnregisterClass(name, (HINSTANCE)PInvoke.GetModuleHandle((PCWSTR)null).Value);
        }
        _current = null;
    }

    // The only callback form NativeAOT takes from native code: a static method behind a function pointer.
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        var self = _current;
        if (self is null || hwnd != self.Handle)
        {
            return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
        }
        try
        {
            return self.Dispatch(msg, wParam, lParam) ?? PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
        }
        catch (Exception e)
        {
            // An exception must never cross back into the native message loop.
            AppLog.Error($"owner window message {msg} failed: {e.GetType().Name}");
            return new LRESULT(0);
        }
    }

    private LRESULT? Dispatch(uint msg, WPARAM wParam, LPARAM lParam)
    {
        switch (msg)
        {
            case PInvoke.WM_HOTKEY:
                _events.OnHotkey((int)wParam.Value);
                return new LRESULT(0);
            case TrayCallbackMessage or MediaTrayCallbackMessage:
                // Version 4: the event in the low word of lParam, the anchor in wParam.
                var x = (short)(wParam.Value & 0xFFFF);
                var y = (short)((wParam.Value >> 16) & 0xFFFF);
                var notification = (uint)(lParam.Value & 0xFFFF);
                if (msg == TrayCallbackMessage)
                {
                    _events.OnTrayCallback(notification, x, y);
                }
                else
                {
                    _events.OnMediaTrayCallback(notification, x, y);
                }
                return new LRESULT(0);
            case PInvoke.WM_SETTINGCHANGE:
                _events.OnSettingChanged(lParam.Value == 0 ? null : Marshal.PtrToStringUni(lParam.Value));
                return null;
            case PInvoke.WM_WTSSESSION_CHANGE:
                _events.OnSessionChanged((uint)wParam.Value);
                return null;
            case PInvoke.WM_POWERBROADCAST:
                _events.OnPowerBroadcast((uint)wParam.Value);
                return null;
            case PInvoke.WM_DEVICECHANGE:
                return _events.OnDeviceChange(wParam, lParam);
            case PInvoke.WM_DISPLAYCHANGE:
                _events.OnDisplayChanged();
                return null;
            case PInvoke.WM_CLOSE:
                // The test harness ends Flash this way; it is "Quit Flash".
                _events.OnQuitRequested();
                return new LRESULT(0);
            case PInvoke.WM_CANCELMODE:
                // A posted cancel closes an open tray menu, so a test never has to inject Esc into
                // whatever window is in front; DefWindowProc then cancels the rest of the mode.
                _ = PInvoke.EndMenu();
                return null;
            case PInvoke.WM_ENDSESSION:
                if (wParam.Value != 0)
                {
                    _events.OnSessionEnding();
                }
                return new LRESULT(0);
            default:
                if (msg == _taskbarCreated && msg != 0)
                {
                    _events.OnTaskbarCreated();
                    return new LRESULT(0);
                }
                return null;
        }
    }
}
