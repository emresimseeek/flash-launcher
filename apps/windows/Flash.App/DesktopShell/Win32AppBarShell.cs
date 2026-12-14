using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;

namespace Flash.App.DesktopShell;

/// <summary>
/// The shell's appbar messages for a bar on any edge (the top bar and the dock), as the "Using Application Desktop Toolbars" guide and the
/// SHAppBarMessage / APPBARDATA pages describe them: every message fills <c>cbSize</c> and <c>hWnd</c>;
/// <c>ABM_QUERYPOS</c> and <c>ABM_SETPOS</c> carry the edge and the rectangle and answer with the adjusted one.
/// </summary>
internal sealed unsafe class Win32AppBarShell : IAppBarShell
{
    /// <inheritdoc />
    public bool New(nint window, uint callbackMessage)
    {
        var data = Data(window);
        data.uCallbackMessage = callbackMessage;
        return PInvoke.SHAppBarMessage(PInvoke.ABM_NEW, &data) != 0;
    }

    /// <inheritdoc />
    public ShellRect QueryPos(nint window, ShellRect proposal, AppBarEdge edge) => Exchange(PInvoke.ABM_QUERYPOS, window, proposal, edge);

    /// <inheritdoc />
    public ShellRect SetPos(nint window, ShellRect rect, AppBarEdge edge) => Exchange(PInvoke.ABM_SETPOS, window, rect, edge);

    /// <inheritdoc />
    public void Remove(nint window)
    {
        var data = Data(window);
        _ = PInvoke.SHAppBarMessage(PInvoke.ABM_REMOVE, &data);
    }

    /// <summary><c>ABM_ACTIVATE</c>, which the guide asks of every appbar on <c>WM_ACTIVATE</c>.</summary>
    public static void Activated(nint window)
    {
        var data = Data(window);
        _ = PInvoke.SHAppBarMessage(PInvoke.ABM_ACTIVATE, &data);
    }

    /// <summary><c>ABM_WINDOWPOSCHANGED</c>, which the guide asks of every appbar on <c>WM_WINDOWPOSCHANGED</c>.</summary>
    public static void WindowPosChanged(nint window)
    {
        var data = Data(window);
        _ = PInvoke.SHAppBarMessage(PInvoke.ABM_WINDOWPOSCHANGED, &data);
    }

    private static ShellRect Exchange(uint message, nint window, ShellRect rect, AppBarEdge edge)
    {
        var data = Data(window);
        data.uEdge = edge switch
        {
            AppBarEdge.Bottom => PInvoke.ABE_BOTTOM,
            AppBarEdge.Left => PInvoke.ABE_LEFT,
            AppBarEdge.Right => PInvoke.ABE_RIGHT,
            _ => PInvoke.ABE_TOP,
        };
        data.rc = new RECT { left = rect.X, top = rect.Y, right = rect.Right, bottom = rect.Bottom };
        _ = PInvoke.SHAppBarMessage(message, &data);
        return ShellRect.FromEdges(data.rc.left, data.rc.top, data.rc.right, data.rc.bottom);
    }

    private static APPBARDATA Data(nint window) => new()
    {
        cbSize = (uint)sizeof(APPBARDATA),
        hWnd = new HWND(window),
    };
}

/// <summary>
/// Routes a bar window's appbar traffic: the shell's notifications arrive as the private callback message given
/// to <c>ABM_NEW</c>, and the guide asks every appbar to answer <c>WM_ACTIVATE</c> and <c>WM_WINDOWPOSCHANGED</c>
/// with <c>ABM_ACTIVATE</c> and <c>ABM_WINDOWPOSCHANGED</c>. A comctl32 subclass sees those messages before WinUI.
/// </summary>
internal static unsafe class AppBarSubclass
{
    private const nuint SubclassId = 0x464C42; // "FLB"

    // The callback is a static function; it reaches each bar's handler through its window handle (UI thread only).
    private static readonly Dictionary<nint, Action<nuint, nint>> _handlers = [];
    private static uint _callbackMessage;

    /// <summary>The private message the shell's appbar notifications arrive as.</summary>
    public static uint CallbackMessage
    {
        get
        {
            if (_callbackMessage == 0)
            {
                _callbackMessage = PInvoke.RegisterWindowMessage("Flash.TopBar.AppBar");
            }
            return _callbackMessage;
        }
    }

    /// <summary>Subclasses <paramref name="window"/>; <paramref name="notify"/> gets each notification code and its lParam.</summary>
    public static bool Attach(nint window, Action<nuint, nint> notify)
    {
        if (_handlers.ContainsKey(window))
        {
            _handlers[window] = notify;
            return true;
        }
        _ = CallbackMessage;
        if (!PInvoke.SetWindowSubclass(new HWND(window), &Proc, SubclassId, 0))
        {
            AppLog.Warn("appbar subclass not installed");
            return false;
        }
        _handlers[window] = notify;
        return true;
    }

    /// <summary>Removes the subclass (before the window closes).</summary>
    public static void Detach(nint window)
    {
        if (_handlers.Remove(window))
        {
            _ = PInvoke.RemoveWindowSubclass(new HWND(window), &Proc, SubclassId);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT Proc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam, nuint id, nuint data)
    {
        try
        {
            if (msg == _callbackMessage && _callbackMessage != 0 && _handlers.TryGetValue((nint)hwnd.Value, out var notify))
            {
                notify(wParam.Value, lParam.Value);
                return new LRESULT(0);
            }
            if (msg == PInvoke.WM_ACTIVATE && _handlers.ContainsKey((nint)hwnd.Value))
            {
                Win32AppBarShell.Activated((nint)hwnd.Value);
            }
            else if (msg == PInvoke.WM_WINDOWPOSCHANGED && _handlers.ContainsKey((nint)hwnd.Value))
            {
                Win32AppBarShell.WindowPosChanged((nint)hwnd.Value);
            }
        }
        catch (Exception)
        {
            // Nothing may cross back into the window procedure; the next notification tries again.
        }
        return PInvoke.DefSubclassProc(hwnd, msg, wParam, lParam);
    }
}
