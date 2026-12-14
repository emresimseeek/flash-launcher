using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.Support;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Restoring a saved window layout (the layout rows of the windows list and their hotkeys).</summary>
public partial class App
{
    private bool _layoutRestoring;
    private CancellationTokenSource? _layoutCancel;

    // The core and the layout list are read here on the UI thread; the launches go back to the UI thread (the
    // catalog and the opener live there), while the waits and moves run on a worker, since each move is a message
    // to another app's window, and the line comes back to the UI thread.
    string? IActionPerformers.ApplyWindowLayout(string id)
    {
        if (_core is not { } core || _runningApps is not { } apps)
        {
            return null;
        }
        if (WindowLayoutRestore.ParseId(id) is not { } layoutId)
        {
            return WindowLayoutRestore.NotFoundText;
        }
        WindowLayout? layout;
        try
        {
            layout = core.WindowLayouts().FirstOrDefault(l => l.Id == layoutId);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"window layouts not read kind={e.Kind}");
            layout = null;
        }
        if (layout is null)
        {
            return WindowLayoutRestore.NotFoundText;
        }
        if (_layoutRestoring)
        {
            return null;
        }
        _layoutRestoring = true;
        var ownAppId = apps.AppIdOf((uint)Environment.ProcessId);
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var cancel = new CancellationTokenSource();
        _layoutCancel = cancel;
        var launcher = new UiThreadLayoutLauncher(queue, LaunchLayoutApp);
        _ = Task.Run(async () =>
        {
            LayoutRestoreResult result;
            try
            {
                // A resolver of its own: the shared one keeps caches the UI thread uses meanwhile. It is never
                // disposed: it watches nothing, and its Dispose would stop the shared foreground watcher.
                var resolver = new Win32RunningApps();
                result = await WindowLayoutLaunch.ApplyAsync(layout, new Win32LayoutWindowDriver(resolver), core.WindowPlace, ownAppId,
                    launcher, LayoutLaunchOptions.Default, Task.Delay, cancel.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                AppLog.Info("window layout restore cancelled");
                return;
            }
            catch (Exception e) when (e is FlashException or InvalidOperationException or ObjectDisposedException)
            {
                AppLog.Warn($"window layout restore failed type={e.GetType().Name}");
                result = new LayoutRestoreResult(0, layout.Entries.Count);
            }
            AppLog.Info($"window layout placed={result.Placed} total={result.Total} minimized={result.Minimized} launched={result.Launched} not_started={result.NotStarted} timed_out={result.TimedOut}");
            _ = queue.TryEnqueue(() =>
            {
                _layoutRestoring = false;
                if (ReferenceEquals(_layoutCancel, cancel))
                {
                    _layoutCancel = null;
                }
                cancel.Dispose();
                if (!_quitting)
                {
                    _executor?.ReportFinished(result.Message);
                }
            });
        });
        return null;
    }

    // UI thread: the layout's app id becomes a catalog id and is opened the way a launcher row opens it.
    private bool LaunchLayoutApp(string appId)
    {
        if (_quitting || _opener is null || _catalog is null)
        {
            return false;
        }
        if (WindowLayoutLaunch.ResolveLaunchId(appId, _catalog.Entries) is not { } launchId)
        {
            AppLog.Info("window layout app not installed");
            return false;
        }
        return _opener.Open(launchId) == OpenOutcome.Opened;
    }

    // Quit stops a restore that still waits for apps; it never places windows after Flash began to close.
    private void CancelWindowLayoutRestore()
    {
        _layoutCancel?.Cancel();
        _layoutCancel = null;
    }

    /// <summary>Runs each launch on the UI thread and hands its answer back to the restore's worker.</summary>
    private sealed class UiThreadLayoutLauncher(Microsoft.UI.Dispatching.DispatcherQueue queue, Func<string, bool> launch) : ILayoutAppLauncher
    {
        public Task<bool> LaunchAsync(string appId, CancellationToken cancel)
        {
            var done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            if (!queue.TryEnqueue(() =>
            {
                _ = done.TrySetResult(!cancel.IsCancellationRequested && launch(appId));
            }))
            {
                _ = done.TrySetResult(false);
            }
            return done.Task.WaitAsync(cancel);
        }
    }
}
