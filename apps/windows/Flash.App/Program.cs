using Flash.Kit.App;
using Flash.Kit.DesktopShell;
using Flash.Kit.Launcher;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Windows.ApplicationModel.Activation;
using Windows.Win32;
using Windows.Win32.Foundation;

namespace Flash.App;

/// <summary>The entry point: reads the activation once, settles the single instance, then starts XAML.</summary>
public static class Program
{
    // A first instance that hangs or is quitting must never keep a second launch alive.
    private static readonly TimeSpan _redirectBound = TimeSpan.FromSeconds(5);

    /// <summary>The launch switches, read once: a packaged app gets its arguments only on the first call.</summary>
    internal static LaunchSwitches Switches { get; private set; } = new();

    /// <summary>The raw argument string, for the timing probe's own check.</summary>
    internal static string RawArguments { get; private set; } = "";

    /// <summary>Whether Windows started Flash through its login task.</summary>
    internal static bool StartedAtLogin { get; private set; }

    /// <summary>A redirected launch that may arrive before the controller exists.</summary>
    internal static ActivationReplay Replay { get; } = new();

    /// <summary>The latest flash:// link a launch carried, kept until the UI thread takes it.</summary>
    internal static LinkInbox Inbox { get; } = new();

    /// <summary>Opens flash:// links once the app attaches; one that arrives earlier waits there.</summary>
    internal static LinkRouter Links { get; } = new();

    private static readonly ActivationGate _gate = new();

    [STAThread]
    private static int Main()
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        var launch = new LaunchContext<AppActivationArguments>(
            () => AppInstance.GetCurrent().GetActivatedEventArgs(),
            a => a.Kind == ExtendedActivationKind.Launch && a.Data is ILaunchActivatedEventArgs l ? l.Arguments : null);
        RawArguments = launch.Arguments;
        // A start at sign-in shows nothing: tray, hotkey and watchers only.
        StartedAtLogin = launch.Activation?.Kind == ExtendedActivationKind.StartupTask;
        Switches = LaunchArguments.Parse(RawArguments);
        var paths = AppPaths.Resolve(Switches);
        if (Switches.RestoresTaskbar)
        {
            // Before the single-instance check: the way out after a crash must work even beside a running Flash.
            new NativeTaskbarGuard(new Flash.App.DesktopShell.Win32TaskbarVisibility(), new FileTaskbarSentinel(Path.Combine(paths.Data, App.TaskbarSentinelFile)))
                .ForceRestore();
            if (Switches.RestoreShell)
            {
                var markers = new FileAppBarMarkers(Path.Combine(paths.Data, App.AppBarMarkersFile));
                _ = new AppBarRegistry(new Flash.App.DesktopShell.Win32AppBarShell(), markers).CleanupStale();
            }
            return 0;
        }

        var key = AppInstance.FindOrRegisterForKey(paths.InstanceKey);
        if (!key.IsCurrent)
        {
            // The foreground right is handed over first; the running instance shows itself.
            _ = PInvoke.AllowSetForegroundWindow(key.ProcessId);
            _ = RedirectWait.Run(() => key.RedirectActivationToAsync(launch.Activation).AsTask(), _redirectBound, ComAwareWait);
            return 0;
        }
        // A cold protocol launch: its link waits for the app (a second process hands its activation over above).
        _ = Inbox.Offer(ProtocolUri(launch.Activation));
        key.Activated += OnRedirected;

        Application.Start(p =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(queue));
            _ = new App(paths);
            if (Inbox.Take() is { } link)
            {
                Links.Request(link);
            }
            _gate.Open(work => queue.TryEnqueue(() => work()), OnRedirectArrived);
        });
        return 0;
    }

    // Raised on a thread the documentation does not name, possibly before XAML has started.
    private static void OnRedirected(object? sender, AppActivationArguments e)
    {
        // The link is read here, on the event's thread: the activation object never crosses to the UI thread.
        _ = Inbox.Offer(ProtocolUri(e));
        if (!_gate.Arrive())
        {
            AppLog.Warn("redirected launch dropped: the app is quitting");
        }
    }

    // On the UI thread: a redirect that brought a link opens it, any other one shows the panel.
    private static void OnRedirectArrived()
    {
        if (Inbox.Take() is { } link)
        {
            Links.Request(link);
            return;
        }
        Replay.Request();
    }

    // Only a protocol activation carries a link; every other kind reads as none.
    private static string? ProtocolUri(AppActivationArguments? activation) =>
        activation is { Kind: ExtendedActivationKind.Protocol, Data: IProtocolActivatedEventArgs protocol } ? protocol.Uri?.AbsoluteUri : null;

    // The STA thread waits in a COM-aware wait, as the redirect's own sample does.
    private static unsafe bool ComAwareWait(WaitHandle done, TimeSpan bound)
    {
        var handle = (HANDLE)done.SafeWaitHandle.DangerousGetHandle();
        uint index;
        return PInvoke.CoWaitForMultipleObjects(0, (uint)bound.TotalMilliseconds, 1, &handle, &index).Succeeded;
    }
}
