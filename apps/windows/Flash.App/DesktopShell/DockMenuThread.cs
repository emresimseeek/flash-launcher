using System.Collections.Concurrent;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.App.Shell;
using Flash.Kit.Shell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>
/// Where the dock's popup menus run: a thread of their own with a hidden owner window. A popup menu is a modal loop
/// (TrackPopupMenuEx) on the calling thread, and on the WinUI thread that loop runs WinUI's dispatcher timers inside
/// it, which makes its CoreMessaging fail fast; here the loop never touches WinUI. The owner is brought to the front
/// first, as the menu needs to close on an outside click (TrackPopupMenuEx remarks); the choice comes back on the UI
/// thread. The thread starts with the first menu and then waits in GetMessage at no cost.
/// </summary>
internal static unsafe class DockMenuThread
{
    private const string ClassName = "FlashDockMenuOwner";
    private const uint WmShow = PInvoke.WM_APP + 0x32;
    private static readonly ConcurrentQueue<Request> _requests = new();
    private static readonly object _gate = new();
    private static HWND _owner;
    private static Thread? _thread;

    /// <summary>The menus' owner window (null until the first menu).</summary>
    public static HWND Owner => _owner;

    /// <summary>Shows <paramref name="rows"/> at the screen point with the alignment flags; <paramref name="done"/>
    /// runs on <paramref name="ui"/> with the chosen row, or null on cancel or when no menu could show.</summary>
    public static void Show(IReadOnlyList<TrayMenuItem> rows, int x, int y, TRACK_POPUP_MENU_FLAGS align, DispatcherQueue ui, Action<TrayMenuItem?> done)
    {
        _requests.Enqueue(new Request(rows, x, y, align, ui, done));
        lock (_gate)
        {
            if (_thread is null)
            {
                // Not disposed here: after a timed-out wait the thread still sets it, and a disposed event would throw
                // on that thread and end the app.
                var ready = new ManualResetEventSlim(false);
                _thread = new Thread(() => Run(ready)) { IsBackground = true, Name = "Flash dock menus" };
                _thread.SetApartmentState(ApartmentState.STA);
                _thread.Start();
                // Creating one window takes a moment; the dock holds open meanwhile.
                _ = ready.Wait(TimeSpan.FromSeconds(2));
            }
        }
        if (_owner.IsNull || !PInvoke.PostMessage(_owner, WmShow, default, default))
        {
            AppLog.Warn("dock menu thread not ready");
            while (_requests.TryDequeue(out var lost))
            {
                Answer(lost, null);
            }
        }
    }

    private static void Run(ManualResetEventSlim ready)
    {
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* name = ClassName)
        {
            var wc = new WNDCLASSEXW { cbSize = (uint)sizeof(WNDCLASSEXW), lpfnWndProc = &WndProc, hInstance = module, lpszClassName = name };
            _ = PInvoke.RegisterClassEx(&wc);
            _owner = PInvoke.CreateWindowEx(WINDOW_EX_STYLE.WS_EX_TOOLWINDOW, name, null, WINDOW_STYLE.WS_POPUP, 0, 0, 0, 0, HWND.Null, HMENU.Null, module, null);
        }
        ready.Set();
        if (_owner.IsNull)
        {
            AppLog.Warn("dock menu owner not created");
            return;
        }
        while (PInvoke.GetMessage(out var msg, HWND.Null, 0, 0) > 0)
        {
            _ = PInvoke.DispatchMessage(&msg);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        try
        {
            if (msg == WmShow)
            {
                while (_requests.TryDequeue(out var request))
                {
                    // Every request is answered, even when its menu fails, or the dock would stay held open.
                    TrayMenuItem? chosen = null;
                    try
                    {
                        chosen = TrayMenu.Show(hwnd, request.Rows, request.X, request.Y, request.Align);
                    }
                    catch (Exception e)
                    {
                        AppLog.Warn($"dock menu not shown type={e.GetType().Name}");
                    }
                    Answer(request, chosen);
                }
                return new LRESULT(0);
            }
            if (msg == PInvoke.WM_CANCELMODE)
            {
                // A posted cancel closes an open dock menu, as it does the tray's, so a test never injects keys.
                _ = PInvoke.EndMenu();
            }
        }
        catch (Exception e)
        {
            // Nothing may unwind out of a window procedure.
            AppLog.Warn($"dock menu failed type={e.GetType().Name}");
        }
        return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
    }

    // The answer runs on the UI queue, where an escaping exception would end the app.
    private static void Answer(Request request, TrayMenuItem? chosen)
    {
        _ = request.Ui.TryEnqueue(() =>
        {
            try
            {
                request.Done(chosen);
            }
            catch (Exception e)
            {
                AppLog.Warn($"dock menu answer failed type={e.GetType().Name}");
            }
        });
    }

    private sealed record Request(IReadOnlyList<TrayMenuItem> Rows, int X, int Y, TRACK_POPUP_MENU_FLAGS Align, DispatcherQueue Ui, Action<TrayMenuItem?> Done);
}
