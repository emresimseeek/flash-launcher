using Flash.App.DesktopShell;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.DesktopShell;
using Flash.Kit.Launcher;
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
    private FlashShellHost? _shellHost;
    private DispatcherQueue? _shellQueue;
    private bool _shellHelperGaveUp;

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

    // Part of SyncDesktopShell: the dock follows its switches and Game Mode, the taskbar the hide switch. The dock
    // runs in helpers\flash-shell.exe when it is there (it then owns the taskbar too); the in-process dock is the
    // fallback for a build without the helper or a helper that kept crashing.
    private void SyncDock(DesktopShellSettings settings, bool game, string? helper)
    {
        if (_appBars is null)
        {
            return;
        }
        if (helper is not null)
        {
            SyncShellHelper(helper, settings, game);
            return;
        }
        StopShellHelper();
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
            // The in-process dock owns the taskbar only while the helper does not run.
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
        StopShellHelper();
        _dock?.Dispose();
        _dock = null;
        RestoreNativeTaskbar();
    }

    // The helper runs while any of its surfaces is on (and it has not given up).
    private string? ShellHelperFor(DesktopShellSettings settings) =>
        (settings.Dock.Enabled || settings.IslandEnabled || settings.TopBarEnabled) && !_shellHelperGaveUp
            ? CoreStart.ResolveShellHelper(AppContext.BaseDirectory)
            : null;

    private void SyncShellHelper(string helper, DesktopShellSettings settings, bool game)
    {
        // One owner at a time: the in-process dock goes, and a taskbar it hid is given back before the helper decides.
        if (_dock is { } old)
        {
            old.Dispose();
            _dock = null;
        }
        if (_taskbar is { IsHidden: true } own)
        {
            own.Restore();
        }
        if (_shellHost is null)
        {
            _shellQueue = DispatcherQueue.GetForCurrentThread();
            _shellHost = new FlashShellHost(helper, Path.Combine(_paths.Data, TaskbarSentinelFile));
            _shellHost.Message += m => _ = _shellQueue?.TryEnqueue(() => OnShellHelperMessage(m));
            _shellHost.GaveUp += () => _ = _shellQueue?.TryEnqueue(OnShellHelperGaveUp);
            _shellHost.Configure(ShellHelperSettings(settings));
            _shellHost.SetGameMode(game);
            _ = _shellHost.Start();
            return;
        }
        _shellHost.Configure(ShellHelperSettings(settings));
        _shellHost.SetGameMode(game);
    }

    private void StopShellHelper()
    {
        _shellHost?.Dispose();
        _shellHost = null;
        _shellTopPx = 0;
    }

    private string ShellHelperSettings(DesktopShellSettings settings)
    {
        var dock = settings.Dock;
        bool? dark = Flash.Kit.Look.ActiveTheme.Current.IsDark;
        var icons = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var pin in dock.Pins)
        {
            var id = DockKeys.AppIdOf(pin.Target) ?? CatalogEntryOf(pin.Target)?.Id;
            if (id is not null && _iconFiles.TryGetValue(id, out var file))
            {
                icons[pin.MatchKey] = file;
            }
        }
        return ShellHelperProtocol.Settings(settings, dark, icons, _shellAccent);
    }

    // Helper lines arrive on its reader thread; this runs on the UI thread. Codes only are logged.
    private void OnShellHelperMessage(ShellHelperMessage message)
    {
        switch (message.Kind)
        {
            case ShellHelperMessageKind.SettingsPatch:
                _desktopShell?.UpdateDock(d => ShellDockPatch.Apply(d, message.Payload, DockPinForPath) ?? d);
                break;
            case ShellHelperMessageKind.Action when message.Code == "open_settings":
                OpenSettingsWindow(new Flash.Kit.Settings.SettingsTarget(Flash.Kit.Settings.SettingsTarget.DesktopShellPage, "", Flash.Kit.Settings.SettingsFocus.Plugin));
                break;
            case ShellHelperMessageKind.Action when message.Code == "open_launcher":
                // The dock's Search button: a click like the tray icon's.
                _controller?.Show(ShowSource.Tray);
                break;
            case ShellHelperMessageKind.Action when message.Code == "reveal_path" && PayloadText(message.Payload, "path") is { Length: > 0 } path:
                _launcher?.Reveal(path, _ => { });
                break;
            case ShellHelperMessageKind.Action when message.Code == "media_prev":
                SendShellMedia(-1);
                break;
            case ShellHelperMessageKind.Action when message.Code == "media_toggle":
                SendShellMedia(0);
                break;
            case ShellHelperMessageKind.Action when message.Code == "media_next":
                SendShellMedia(1);
                break;
            case ShellHelperMessageKind.Action when message.Code == "timer_toggle":
                _floatingTimer?.TogglePlayPause();
                break;
            case ShellHelperMessageKind.Action when message.Code == "timer_cancel":
                _floatingTimer?.Stop();
                break;
            case ShellHelperMessageKind.Action when message.Code is "open_ai" or "timer_start" or "timer_add" or "open_timer" or "weather_refresh" or "open_task_manager":
                _ = OnShellChipAction(message.Code, message.Payload);
                break;
            case ShellHelperMessageKind.Action when message.Code is "sparks_open" or "sparks_approve" or "sparks_deny":
                OnShellSparksAction(message.Code, message.Payload);
                break;
            case ShellHelperMessageKind.Action when message.Code == "hide_top_bar":
                _desktopShell?.SetTopBar(false);
                break;
            case ShellHelperMessageKind.State:
                _shellTopPx = message.TopPx;
                break;
            case ShellHelperMessageKind.Action when message.Code == "dock_fault":
                AppLog.Warn($"shell dock fault code={PayloadText(message.Payload, "code") ?? "unknown"}");
                break;
            case ShellHelperMessageKind.Fault:
                AppLog.Warn($"shell helper fault code={message.Code ?? "unknown"}");
                break;
            case ShellHelperMessageKind.Hello:
            case ShellHelperMessageKind.Ready:
            case ShellHelperMessageKind.Pong:
            case ShellHelperMessageKind.Action:
            default:
                break;
        }
    }

    private void OnShellHelperGaveUp()
    {
        _shellHelperGaveUp = true;
        StopShellHelper();
        SyncDesktopShell();
    }

    private static string? PayloadText(string? payload, string name)
    {
        if (payload is null)
        {
            return null;
        }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(payload);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                && doc.RootElement.TryGetProperty(name, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.String
                ? v.GetString()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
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
        return DockKeys.ProgramName(exePath) is { Length: > 0 } file ? file : appId ?? "App";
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
        return new DockPin(path, DockKeys.Normalize(path), CatalogEntryOf(path)?.Name ?? DockKeys.ProgramName(path));
    }

    private AppEntry? CatalogEntryOf(string? program) =>
        string.IsNullOrEmpty(program) ? null
            : _catalog?.Entries.FirstOrDefault(e => string.Equals(e.TargetPath, program, StringComparison.OrdinalIgnoreCase));
}
