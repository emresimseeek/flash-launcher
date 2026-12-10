using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Keys;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>The hook's own thread: it installs the hook, pumps messages, and removes the hook on stop.</summary>
internal sealed unsafe partial class HookThread : IDisposable
{
    private static KeyRelay? _relay;
    private readonly Thread _thread;
    private readonly ManualResetEventSlim _started = new();
    private uint _threadId;

    /// <summary>0, or the error of the hook install.</summary>
    public int Error { get; private set; }

    public HookThread(KeyRelay relay)
    {
        _relay = relay;
        _thread = new Thread(Loop) { IsBackground = true, Name = "keys hook" };
        _thread.Start();
        _ = _started.Wait(TimeSpan.FromSeconds(2));
    }

    private void Loop()
    {
        _threadId = PInvoke.GetCurrentThreadId();
        // The exe holds the callback's code: a global low-level hook takes the module that contains it.
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        var hook = PInvoke.SetWindowsHookEx(WINDOWS_HOOK_ID.WH_KEYBOARD_LL, &Callback, (HINSTANCE)module.Value, 0);
        if (hook.IsNull)
        {
            Error = Math.Max(Marshal.GetLastPInvokeError(), 1);
            _started.Set();
            return;
        }
        _started.Set();
        MSG msg;
        while (PInvoke.GetMessage(&msg, HWND.Null, 0, 0) > 0)
        {
            _ = PInvoke.DispatchMessage(&msg);
        }
        if (!PInvoke.UnhookWindowsHookEx(hook))
        {
            AppLog.Warn($"keyboard hook not removed error={Marshal.GetLastPInvokeError()}");
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT Callback(int code, WPARAM wParam, LPARAM lParam)
    {
        if (code >= 0 && _relay is { } relay)
        {
            try
            {
                var info = (KBDLLHOOKSTRUCT*)lParam.Value;
                var flags = info->flags;
                relay.Enqueue(new RawKey(
                    (flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_UP) != 0,
                    (ushort)info->vkCode,
                    (ushort)info->scanCode,
                    (flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_EXTENDED) != 0,
                    KeyFacts.Tag(info->dwExtraInfo),
                    (flags & KBDLLHOOKSTRUCT_FLAGS.LLKHF_INJECTED) != 0,
                    (ushort)info->scanCode));
            }
            catch (Exception)
            {
                // Nothing may cross back into the system's call; the key still goes on.
            }
        }
        return PInvoke.CallNextHookEx(HHOOK.Null, code, wParam, lParam);
    }

    public void Dispose()
    {
        if (_threadId != 0)
        {
            _ = PInvoke.PostThreadMessage(_threadId, PInvoke.WM_QUIT, default, default);
        }
        if (!_thread.Join(TimeSpan.FromSeconds(1)))
        {
            AppLog.Warn("keyboard hook thread did not end in time");
        }
        _started.Dispose();
    }
}
