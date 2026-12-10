using System.Diagnostics;
using System.Runtime.InteropServices;
using Flash.Kit.Apps;
using Windows.Win32;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.Shell.Common;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Platform;

/// <summary>
/// Opens apps: packaged ones on the UI thread, classic ones on a shell STA of their own. Flash still holds the foreground when a
/// launch starts, so it first lets any process take the foreground: the app it starts is not "started by"
/// Flash in the sense the foreground rules mean, and would otherwise open behind other windows.
/// </summary>
internal sealed unsafe partial class AppLauncher : IAppLauncher, IDisposable
{
    private readonly System.Collections.Concurrent.BlockingCollection<Action> _shell = [];
    private readonly Thread _worker;
    private readonly Action<string, int, double> _shellDone;

    /// <param name="shellDone">Runs on the UI thread after each shell launch with its result and duration.</param>
    /// <param name="post">Runs work on the UI thread.</param>
    public AppLauncher(Action<string, int, double> shellDone, Action<Action> post)
    {
        _shellDone = (id, result, ms) => post(() => shellDone(id, result, ms));
        // The shell launch measured about 200 ms on the UI thread, so it runs on its own STA, set up the
        // way ShellExecuteEx's page asks: apartment-threaded with OLE1 DDE off.
        _worker = new Thread(ShellLoop) { IsBackground = true, Name = "shell launch" };
        // A thread started without an apartment is MTA, and a later STA request then fails.
        _worker.SetApartmentState(ApartmentState.STA);
        _worker.Start();
    }

    /// <summary>The shell thread's COM set-up result (S_FALSE: already an STA, as asked).</summary>
    public int ComInit { get; private set; }

    /// <summary>The shell thread's apartment as the runtime reports it.</summary>
    public string Apartment { get; private set; } = "";

    /// <summary>The last packaged activation's own duration on the UI thread, in milliseconds; a shell
    /// launch leaves it alone, so a failed activation's time survives its shell retry.</summary>
    public double LastMs { get; private set; }

    public int ActivatePackaged(string id)
    {
        var watch = Stopwatch.StartNew();
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        IApplicationActivationManager* manager = null;
        try
        {
            var hr = ApplicationActivationManager.CreateInstance(out manager);
            if (hr.Failed)
            {
                return hr.Value;
            }
            uint pid;
            fixed (char* aumid = id)
            {
                return manager->ActivateApplication(aumid, null, ACTIVATEOPTIONS.AO_NONE, &pid).Value;
            }
        }
        finally
        {
            if (manager is not null)
            {
                manager->Release();
            }
            LastMs = watch.Elapsed.TotalMilliseconds;
        }
    }

    // 0 means queued, not opened: the shell call takes about 200 ms, longer than a keystroke may block
    // the UI thread, so its real result arrives later through the done callback.
    public int OpenThroughShell(string id)
    {
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        _shell.Add(() =>
        {
            var watch = Stopwatch.StartNew();
            var result = Shell(id);
            _shellDone(id, result, watch.Elapsed.TotalMilliseconds);
        });
        return 0;
    }

    /// <summary>Opens a File Explorer window on the file's folder with the file selected, on the shell
    /// thread: parsing a path may touch the disk or the network, which the parse page says belongs off the
    /// UI thread. <paramref name="done"/> gets the HRESULT on the shell thread.</summary>
    public void Reveal(string path, Action<int> done)
    {
        _ = PInvoke.AllowSetForegroundWindow(PInvoke.ASFW_ANY);
        _shell.Add(() => done(RevealOnShell(path)));
    }

    // A full item list with no children selects that one item in its parent folder.
    private static int RevealOnShell(string path)
    {
        ITEMIDLIST* item = null;
        fixed (char* name = path)
        {
            var parsed = PInvoke.SHParseDisplayName(name, null, &item, 0, null);
            if (parsed.Failed)
            {
                return parsed.Value;
            }
        }
        try
        {
            return PInvoke.SHOpenFolderAndSelectItems(item, 0, null, 0).Value;
        }
        finally
        {
            // Item lists come from the COM task allocator.
            PInvoke.CoTaskMemFree(item);
        }
    }

    private void ShellLoop()
    {
        // The runtime initialized COM for this STA before this method ran, so this call returns S_FALSE
        // and no page says it still applies the DDE flag; it is kept, and its result goes to the timing
        // file, so the record shows what COM answered.
        var hr = PInvoke.CoInitializeEx(null, Windows.Win32.System.Com.COINIT.COINIT_APARTMENTTHREADED | Windows.Win32.System.Com.COINIT.COINIT_DISABLE_OLE1DDE);
        ComInit = hr.Value;
        Apartment = Thread.CurrentThread.GetApartmentState().ToString();
        if (hr.Failed)
        {
            Flash.Kit.Support.AppLog.Warn($"shell launch thread com hr=0x{hr.Value:X8}");
        }
        try
        {
            foreach (var job in _shell.GetConsumingEnumerable())
            {
                job();
            }
        }
        finally
        {
            // Every successful initialization, S_FALSE included, is balanced on the same thread.
            if (hr.Succeeded)
            {
                PInvoke.CoUninitialize();
            }
        }
    }

    // The app list's own item path: the shell resolves it to the app, as the Start menu does.
    private static int Shell(string id)
    {
        {
            fixed (char* verb = "open")
            fixed (char* file = @"shell:AppsFolder\" + id)
            {
                var info = new SHELLEXECUTEINFOW
                {
                    cbSize = (uint)sizeof(SHELLEXECUTEINFOW),
                    // This thread waits on a queue, not a message loop, so the shell must finish its
                    // work before returning; and the launch is the user's own, which the shell logs
                    // for its frequently-used lists.
                    fMask = PInvoke.SEE_MASK_FLAG_NO_UI | PInvoke.SEE_MASK_NOASYNC | PInvoke.SEE_MASK_FLAG_LOG_USAGE,
                    lpVerb = verb,
                    lpFile = file,
                    nShow = (int)SHOW_WINDOW_CMD.SW_SHOWNORMAL,
                };
                return PInvoke.ShellExecuteEx(&info) ? 0 : Marshal.GetLastPInvokeError();
            }
        }
    }

    public void Dispose()
    {
        _shell.CompleteAdding();
        _ = _worker.Join(TimeSpan.FromSeconds(2));
    }
}
