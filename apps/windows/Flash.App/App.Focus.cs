using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Foreground-window watch helper shared by Auto-Quit. Flash Focus enforcement was removed in v0.3.1,
/// while Focus Dimmer remains an independent tool in <c>App.FocusDim.cs</c>.
/// </summary>
public partial class App
{
    private void RefreshForegroundWatch()
    {
        if (_runningApps is null)
        {
            return;
        }
        var autoQuit = _idleApps?.Settings.IsEnabled == true;
        if (!autoQuit)
        {
            _runningApps.StopWatching();
            return;
        }
        if (!_runningApps.WatchForeground(id => _idleApps?.Activated(id)))
        {
            AppLog.Warn("foreground watch not started");
        }
    }
}
