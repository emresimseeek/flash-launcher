using Flash.App.DesktopShell;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App;

/// <summary>
/// Flash Dock: a floating dock of pinned and running apps, folder stacks and the Recycle Bin on a screen edge. Off
/// until the user turns it on. It hides while a fullscreen game is in front, and its optional screen reservation
/// shares the top bar's crash-safe record. Hiding the Windows taskbar is a separate opt-in: the taskbar is shown
/// again on every way out (the switch, quit, process exit, an unhandled exception, the end of the session), and a
/// mark written before the hide lets the next start or <c>--restore-taskbar</c> put it right after a crash. A test
/// launch never builds the dock or touches the taskbar.
/// </summary>
public partial class App
{
    /// <summary>The file marking a taskbar the dock hid and has not yet shown again.</summary>
    internal const string TaskbarSentinelFile = "taskbar-hidden.json";

    private DockController? _dock;
    private NativeTaskbarGuard? _taskbar;

    // Called by StartDesktopShell once the appbar record is cleaned up (never in a test launch).
    private void StartDock()
    {
        _taskbar = new NativeTaskbarGuard(new Win32TaskbarVisibility(), new FileTaskbarSentinel(Path.Combine(_paths.Data, TaskbarSentinelFile)));
        _ = _taskbar.RecoverStale();
        // A console host's Ctrl+C is one more way out; the app has none, but a debug run does.
        Console.CancelKeyPress += (_, _) => ReleaseShellReservations();
    }

    private void ToggleFlashDock()
    {
        if (_desktopShell is not { } shell)
        {
            ((IActionHost)this).SetActionStatus("Flash Dock is not available");
            return;
        }
        ((IActionHost)this).SetActionStatus(shell.ToggleDock());
    }

    // Part of SyncDesktopShell: the dock follows its switches and Game Mode, the taskbar the hide switch.
    private void SyncDock(DesktopShellSettings settings, bool game)
    {
        if (_appBars is null)
        {
            return;
        }
        if (settings.Dock.Enabled && _dock is null)
        {
            _dock = new DockController(DispatcherQueue.GetForCurrentThread(), new DockHost(
                _desktopShell!, Appearance, DockIconFile, DockAppName, DockPinForPath,
                monitor => _topBar?.InsetOn(monitor) ?? 0,
                path => _launcher?.Reveal(path, _ => { }),
                () => OpenSettingsWindow(),
                KeepNativeTaskbarHidden), _appBars);
        }
        _dock?.Update(settings.Dock, game);
        if (!settings.Dock.Enabled && _dock is { } dock)
        {
            dock.Dispose();
            _dock = null;
        }
        try
        {
            _taskbar?.Apply(NativeTaskbarGuard.Wanted(settings.Dock, Program.Switches.IsTestLaunch));
        }
        catch (Exception e)
        {
            AppLog.Warn($"taskbar switch failed type={e.GetType().Name}");
        }
    }

    // Explorer shows a hidden taskbar again on its own (the pointer at an auto-hide edge, a shell refresh): while the
    // dock holds it hidden, it is hidden again.
    private void KeepNativeTaskbarHidden()
    {
        if (_taskbar is { IsHidden: true } guard && Win32TaskbarVisibility.AnyShown())
        {
            _ = guard.Hide();
        }
    }

    // Explorer restarted: its new taskbar shows, so a dock that hides it hides it again.
    private void OnDockTaskbarCreated()
    {
        if (_taskbar is { IsHidden: true } guard)
        {
            _ = guard.Hide();
        }
    }

    private void RestoreNativeTaskbar()
    {
        try
        {
            _taskbar?.Restore();
        }
        catch (Exception e)
        {
            AppLog.Warn($"taskbar restore failed type={e.GetType().Name}");
        }
    }

    private void DisposeDock()
    {
        _dock?.Dispose();
        _dock = null;
        RestoreNativeTaskbar();
    }

    // The icon the launcher already drew for the app: by the pin's app id, the window's app id, or its program.
    private string? DockIconFile(DockItem item)
    {
        var id = DockKeys.AppIdOf(item.Target) ?? item.Windows.Select(w => w.AppId).FirstOrDefault(a => a is not null);
        if (id is not null && _iconFiles.TryGetValue(id, out var file))
        {
            return file;
        }
        var program = item.Windows.Select(w => w.ExePath).FirstOrDefault(p => p is not null) ?? item.Target;
        return CatalogEntryOf(program) is { } entry && _iconFiles.TryGetValue(entry.Id, out var byProgram) ? byProgram : null;
    }

    private string DockAppName(string? appId, string? exePath)
    {
        if (appId is not null && _catalog?.Find(appId)?.Name is { Length: > 0 } byId)
        {
            return byId;
        }
        if (CatalogEntryOf(exePath)?.Name is { Length: > 0 } byProgram)
        {
            return byProgram;
        }
        return Path.GetFileNameWithoutExtension(exePath) is { Length: > 0 } file ? file : appId ?? "App";
    }

    // A dropped program pins by its path; a dropped shortcut by the program of the launcher's app of the same name,
    // so its windows still meet it (a shortcut nobody lists still opens, it only shows no running dot).
    private DockPin? DockPinForPath(string path)
    {
        var name = Path.GetFileNameWithoutExtension(path);
        if (path.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase)
            && _catalog?.Entries.FirstOrDefault(e => string.Equals(e.Name, name, StringComparison.OrdinalIgnoreCase)) is { } entry)
        {
            var key = entry.TargetPath is { Length: > 0 } target ? target : entry.Id;
            return new DockPin(path, DockKeys.Normalize(key), entry.Name);
        }
        return new DockPin(path, DockKeys.Normalize(path), CatalogEntryOf(path)?.Name ?? name);
    }

    private AppEntry? CatalogEntryOf(string? program) =>
        string.IsNullOrEmpty(program) ? null
            : _catalog?.Entries.FirstOrDefault(e => string.Equals(e.TargetPath, program, StringComparison.OrdinalIgnoreCase));
}
