using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Support;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Restoring a saved window layout (the layout rows of the windows list and their hotkeys).</summary>
public partial class App
{
    private bool _layoutRestoring;

    // The core and the layout list are read here on the UI thread; the moves run on a worker, since each one
    // is a message to another app's window, and the line comes back to the UI thread.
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
        _ = Task.Run(() =>
        {
            LayoutRestoreResult result;
            try
            {
                // A resolver of its own: the shared one keeps caches the UI thread uses meanwhile. It is never
                // disposed: it watches nothing, and its Dispose would stop the shared foreground watcher.
                var resolver = new Win32RunningApps();
                result = WindowLayoutRestore.Apply(layout, new Win32LayoutWindowDriver(resolver), core.WindowPlace, ownAppId);
            }
            catch (Exception e) when (e is FlashException or InvalidOperationException or ObjectDisposedException)
            {
                AppLog.Warn($"window layout restore failed type={e.GetType().Name}");
                result = new LayoutRestoreResult(0, layout.Entries.Count);
            }
            AppLog.Info($"window layout placed={result.Placed} total={result.Total} minimized={result.Minimized}");
            _ = queue.TryEnqueue(() =>
            {
                _layoutRestoring = false;
                if (!_quitting)
                {
                    _executor?.ReportFinished(result.Message);
                }
            });
        });
        return null;
    }
}
