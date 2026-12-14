using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Com;
using Windows.Win32.System.Variant;
using Windows.Win32.UI.Shell;

namespace Flash.App.Platform;

/// <summary>
/// The selection of one File Explorer tab, read through the shell's window list: each open folder window is
/// asked for its browser, the browser for its active view, and the view whose window is the focused tab's
/// <c>SHELLDLL_DefView</c> answers (tabs of one frame share the frame's handle, so the frame alone would not
/// say which tab). Runs off the UI thread; File Explorer answers from its own process. Paths are never logged.
/// </summary>
internal static unsafe class Win32ExplorerSelection
{
    private const uint SvgioAllView = 0x2;
    private const uint SvsiSelect = 0x1;
    private const uint SvsiDeselectOthers = 0x4;
    private const uint SvsiEnsureVisible = 0x8;
    private const uint SvsiFocused = 0x10;

    // File Explorer answers in milliseconds; a hung one must not hold the preview.
    private const int AnswerWaitMs = 3000;

    /// <summary>The file-system path of the first selected item in the tab whose view window is
    /// <paramref name="defView"/>, or null (nothing selected, a virtual item, or the tab is gone).</summary>
    public static string? Read(nint defView) => WithView(defView, view => SelectedPath(view));

    /// <summary>Moves the selection <paramref name="delta"/> items (the preview's arrow keys while it has the
    /// focus) and returns the new item's path.</summary>
    public static string? Move(nint defView, int delta) => WithView(defView, pointer =>
    {
        IFolderView2* view = pointer;
        int focused = -1;
        int count = 0;
        if (view->GetFocusedItem(&focused).Failed || view->ItemCount(SvgioAllView, &count).Failed || count == 0)
        {
            return null;
        }
        var next = Math.Clamp((focused < 0 ? 0 : focused) + delta, 0, count - 1);
        return view->SelectItem(next, SvsiSelect | SvsiDeselectOthers | SvsiEnsureVisible | SvsiFocused).Succeeded
            ? SelectedPath(view)
            : null;
    });

    private static string? SelectedPath(IFolderView2* view)
    {
        IShellItemArray* items = null;
        IShellItem* item = null;
        PWSTR path = default;
        try
        {
            if (view->GetSelection(false, &items).Failed || items is null || items->GetItemAt(0, &item).Failed || item is null)
            {
                return null;
            }
            return item->GetDisplayName(SIGDN.SIGDN_FILESYSPATH, &path).Succeeded && path.Value is not null ? path.ToString() : null;
        }
        finally
        {
            if (path.Value is not null)
            {
                PInvoke.CoTaskMemFree(path.Value);
            }
            ComPtr.Release(item);
            ComPtr.Release(items);
        }
    }

    // IOleWindow::GetWindow is an input-synchronous call, which COM refuses from the multithreaded apartment
    // (RPC_E_CANTCALLOUT_ININPUTSYNCCALL), so the question runs on a short-lived single-threaded apartment thread.
    private static string? WithView(nint defView, Func<Pointer, string?> work)
    {
        if (defView == 0)
        {
            return null;
        }
        string? answer = null;
        var thread = new Thread(() => answer = AskOnThisThread(defView, work)) { IsBackground = true, Name = "explorer selection" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return thread.Join(AnswerWaitMs) ? answer : null;
    }

    private static string? AskOnThisThread(nint defView, Func<Pointer, string?> work)
    {
        var init = PInvoke.CoInitializeEx(null, COINIT.COINIT_APARTMENTTHREADED);
        IShellWindows* windows = null;
        try
        {
            if (ShellWindows.CreateInstance(out windows).Failed || windows is null)
            {
                return null;
            }
            var count = 0;
            _ = windows->get_Count(&count);
            for (var i = 0; i < count; i++)
            {
                IFolderView2* view = FolderViewAt(windows, i, (HWND)defView);
                if (view is null)
                {
                    continue;
                }
                try
                {
                    return work(new Pointer(view));
                }
                finally
                {
                    ComPtr.Release(view);
                }
            }
            return null;
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"explorer selection failed type={e.GetType().Name}");
            return null;
        }
        finally
        {
            ComPtr.Release(windows);
            if (init.Succeeded)
            {
                PInvoke.CoUninitialize();
            }
        }
    }

    // The folder view of shell window <paramref name="index"/> when its active view is <paramref name="defView"/>.
    private static IFolderView2* FolderViewAt(IShellWindows* windows, int index, HWND defView)
    {
        IDispatch* dispatch = null;
        Windows.Win32.System.Com.IServiceProvider* services = null;
        IShellBrowser* browser = null;
        IShellView* shellView = null;
        try
        {
            var at = new VARIANT();
            at.vt = VARENUM.VT_I4;
            at.lVal = index;
            if (windows->Item(at, &dispatch).Failed || dispatch is null)
            {
                return null;
            }
            var serviceIid = typeof(Windows.Win32.System.Com.IServiceProvider).GUID;
            if (dispatch->QueryInterface(&serviceIid, (void**)&services).Failed || services is null)
            {
                return null;
            }
            var topLevel = PInvoke.SID_STopLevelBrowser;
            var browserIid = typeof(IShellBrowser).GUID;
            if (services->QueryService(&topLevel, &browserIid, (void**)&browser).Failed || browser is null
                || browser->QueryActiveShellView(&shellView).Failed || shellView is null)
            {
                return null;
            }
            HWND window = default;
            if (shellView->GetWindow(&window).Failed || window != defView)
            {
                return null;
            }
            var viewIid = typeof(IFolderView2).GUID;
            IFolderView2* view = null;
            return shellView->QueryInterface(&viewIid, (void**)&view).Succeeded ? view : null;
        }
        finally
        {
            ComPtr.Release(shellView);
            ComPtr.Release(browser);
            ComPtr.Release(services);
            ComPtr.Release(dispatch);
        }
    }

    /// <summary>A folder view passed into a lambda (pointers cannot be captured).</summary>
    private readonly struct Pointer(IFolderView2* value)
    {
        public IFolderView2* Value { get; } = value;

        public static implicit operator IFolderView2*(Pointer pointer) => pointer.Value;
    }
}
