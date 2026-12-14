using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Accessibility;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>What a window event means for the dock.</summary>
internal enum DockWatchEvent
{
    /// <summary>A window appeared, went away, was renamed, minimized or restored: the list may have changed.</summary>
    Windows,

    /// <summary>Another window came to the front.</summary>
    Foreground,

    /// <summary>A window moved or changed size: only the smart auto-hide overlap may have changed.</summary>
    Moved,
}

/// <summary>
/// The dock's out-of-context WinEvent hooks on the UI thread (the events arrive as messages there; nothing is
/// injected into other processes), so the dock learns of a window opening, closing, being renamed, minimized,
/// restored, moved or brought forward the moment it happens and never polls. Only top-level window events pass
/// (<c>OBJID_WINDOW</c>, <c>CHILDID_SELF</c>); the event names the window handle and nothing else leaves this class.
/// The move hook is installed only while smart auto-hide needs it.
/// </summary>
internal sealed unsafe partial class Win32DockWatch : IDisposable
{
    // The hooks' callback is a static function; it reaches the one dock watch running through this (separate from
    // the top bar's foreground watch, so the two never silence each other).
    private static Win32DockWatch? _running;

    private readonly Action<DockWatchEvent> _changed;
    private readonly List<HWINEVENTHOOK> _hooks = [];
    private HWINEVENTHOOK _moveHook;

    /// <summary>Creates the watch; <paramref name="changed"/> runs on the UI thread for every event that passes.</summary>
    public Win32DockWatch(Action<DockWatchEvent> changed) => _changed = changed;

    /// <summary>Whether the hooks are installed.</summary>
    public bool IsRunning => _hooks.Count > 0;

    /// <summary>Installs the hooks; false when the system refused them.</summary>
    public bool Start()
    {
        if (_hooks.Count > 0)
        {
            return true;
        }
        _running = this;
        // Ranges keep the hook count small: create..hide covers create, destroy, show and hide.
        Hook(PInvoke.EVENT_OBJECT_CREATE, PInvoke.EVENT_OBJECT_HIDE);
        Hook(PInvoke.EVENT_OBJECT_NAMECHANGE, PInvoke.EVENT_OBJECT_NAMECHANGE);
        Hook(PInvoke.EVENT_SYSTEM_FOREGROUND, PInvoke.EVENT_SYSTEM_FOREGROUND);
        Hook(PInvoke.EVENT_SYSTEM_MOVESIZEEND, PInvoke.EVENT_SYSTEM_MOVESIZEEND);
        Hook(PInvoke.EVENT_SYSTEM_MINIMIZESTART, PInvoke.EVENT_SYSTEM_MINIMIZEEND);
        if (_hooks.Count == 0)
        {
            _running = null;
            return false;
        }
        return true;
    }

    /// <summary>Installs or removes the move hook (window moves and maximizes, for smart auto-hide).</summary>
    public void WatchMoves(bool on)
    {
        if (on && _moveHook.IsNull && _hooks.Count > 0)
        {
            _moveHook = PInvoke.SetWinEventHook(PInvoke.EVENT_OBJECT_LOCATIONCHANGE, PInvoke.EVENT_OBJECT_LOCATIONCHANGE,
                HMODULE.Null, &OnEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT | PInvoke.WINEVENT_SKIPOWNPROCESS);
        }
        else if (!on && !_moveHook.IsNull)
        {
            _ = PInvoke.UnhookWinEvent(_moveHook);
            _moveHook = default;
        }
    }

    /// <summary>Removes every hook.</summary>
    public void Stop()
    {
        WatchMoves(false);
        foreach (var hook in _hooks)
        {
            _ = PInvoke.UnhookWinEvent(hook);
        }
        _hooks.Clear();
        if (ReferenceEquals(_running, this))
        {
            _running = null;
        }
    }

    /// <inheritdoc />
    public void Dispose() => Stop();

    /// <summary>The kind of <paramref name="eventId"/>, or null for an event the dock ignores.</summary>
    internal static DockWatchEvent? Classify(uint eventId, int objectId, int childId)
    {
        if (eventId == PInvoke.EVENT_SYSTEM_FOREGROUND)
        {
            return DockWatchEvent.Foreground;
        }
        if (eventId is PInvoke.EVENT_SYSTEM_MINIMIZESTART or PInvoke.EVENT_SYSTEM_MINIMIZEEND)
        {
            return DockWatchEvent.Windows;
        }
        if (eventId == PInvoke.EVENT_SYSTEM_MOVESIZEEND)
        {
            return DockWatchEvent.Moved;
        }
        // The object events fire for every control inside every window; only a top-level window's own count.
        if (objectId != (int)OBJECT_IDENTIFIER.OBJID_WINDOW || childId != PInvoke.CHILDID_SELF)
        {
            return null;
        }
        return eventId == PInvoke.EVENT_OBJECT_LOCATIONCHANGE ? DockWatchEvent.Moved : DockWatchEvent.Windows;
    }

    private void Hook(uint first, uint last)
    {
        var hook = PInvoke.SetWinEventHook(first, last, HMODULE.Null, &OnEvent, 0, 0, PInvoke.WINEVENT_OUTOFCONTEXT | PInvoke.WINEVENT_SKIPOWNPROCESS);
        if (!hook.IsNull)
        {
            _hooks.Add(hook);
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static void OnEvent(HWINEVENTHOOK hook, uint eventId, HWND hwnd, int objectId, int childId, uint threadId, uint timeMs)
    {
        try
        {
            if (_running is { } watch && !hwnd.IsNull && Classify(eventId, objectId, childId) is { } kind
                && (kind == DockWatchEvent.Foreground || !PInvoke.IsWindow(hwnd) || PInvoke.GetAncestor(hwnd, GET_ANCESTOR_FLAGS.GA_ROOT) == hwnd))
            {
                watch._changed(kind);
            }
        }
        catch (Exception)
        {
            // Nothing may cross back into the system's call; the next event reads again.
        }
    }
}
