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

        var key = AppInstance.FindOrRegisterForKey(paths.InstanceKey);
        if (!key.IsCurrent)
        {
            // The foreground right is handed over first; the running instance shows itself.
            _ = PInvoke.AllowSetForegroundWindow(key.ProcessId);
            _ = RedirectWait.Run(() => key.RedirectActivationToAsync(launch.Activation).AsTask(), _redirectBound, ComAwareWait);
            return 0;
        }
        key.Activated += OnRedirected;

        Application.Start(p =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(queue));
            _ = new App(paths);
            _gate.Open(work => queue.TryEnqueue(() => work()), Replay.Request);
        });
        return 0;
    }

    // Raised on a thread the documentation does not name, possibly before XAML has started.
    private static void OnRedirected(object? sender, AppActivationArguments e)
    {
        if (!_gate.Arrive())
        {
            AppLog.Warn("redirected launch dropped: the app is quitting");
        }
    }

    // The STA thread waits in a COM-aware wait, as the redirect's own sample does.
    private static unsafe bool ComAwareWait(WaitHandle done, TimeSpan bound)
    {
        var handle = (HANDLE)done.SafeWaitHandle.DangerousGetHandle();
        uint index;
        return PInvoke.CoWaitForMultipleObjects(0, (uint)bound.TotalMilliseconds, 1, &handle, &index).Succeeded;
    }
}
