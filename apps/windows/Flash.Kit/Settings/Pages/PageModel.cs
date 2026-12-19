using Flash.Kit.Files;
using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>Opens files and folders for the settings pages; the app goes through the shell.</summary>
public interface IShellOpener
{
    /// <summary>Opens with the default handler; false when the shell refused.</summary>
    bool Open(string path);

    /// <summary>Opens the "open with" chooser; false when the shell refused.</summary>
    bool OpenWith(string path);
}

/// <summary>What the page models need beyond the core; the app fills it, the tests fake it.</summary>
public sealed class SettingsServices
{
    /// <summary>The title of an item key from the app catalog, the quicklinks or the home block held now.</summary>
    public Func<string, string?> TitleOf { get; init; } = _ => null;

    /// <summary>The auto-updater, when this run has one (a packaged run that is not a test launch).</summary>
    public Flash.Kit.Update.UpdateService? Updates { get; init; }

    /// <summary>The login switch.</summary>
    public LoginToggle? Login { get; init; }

    /// <summary>The launcher hotkey's status line, or null when it works.</summary>
    public Func<string?> LauncherStatus { get; init; } = () => null;

    /// <summary>The command hotkeys' registrations.</summary>
    public Func<CommandHotKeys?> CommandHotkeys { get; init; } = () => null;

    /// <summary>The Game Mode Guard, when the app runs one.</summary>
    public Flash.Kit.GameMode.GameModeGuard? GameMode { get; init; }

    /// <summary>Space Quick Look, when the app runs it.</summary>
    public Flash.Kit.QuickLook.SpaceQuickLookSession? QuickLook { get; init; }

    /// <summary>The desktop shell switches (Flash Island and Flash Top Bar), when the app runs them.</summary>
    public Flash.Kit.DesktopShell.DesktopShellSession? DesktopShell { get; init; }

    /// <summary>Rebuilds the home after a change that alters it.</summary>
    public Action Prefetch { get; init; } = () => { };

    /// <summary>The shell.</summary>
    public IShellOpener? Shell { get; init; }

    /// <summary>The data, log and cache folders.</summary>
    public DataPaths? Paths { get; init; }

    /// <summary>The clipboard watcher's state line.</summary>
    public Func<string> ClipboardState { get; init; } = () => "Clipboard history is on";

    /// <summary>The snippet watcher's state line.</summary>
    public Func<int, string> SnippetsState { get; init; } = count => count == 0 ? "No snippets yet" : "Snippets expand as you type";

    /// <summary>Runs after every snippet the editor added, changed or removed: the key watcher may start or stop.</summary>
    public Action SnippetsWritten { get; init; } = () => { };

    /// <summary>The checks a recorded combo passes before it is written.</summary>
    public Func<Combo, string?> RecorderRefusal { get; init; } = _ => null;

    /// <summary>A trial registration of a combo: 0, or the Win32 error (1409 when another app holds it).</summary>
    public Func<Combo, int> TrialRegister { get; init; } = _ => 0;

    /// <summary>The file index's lines; null when the app has none.</summary>
    public FilesStatus? Files { get; init; }

    /// <summary>Rebuild on the Files page; null asks the core for a scan directly.</summary>
    public Action? RebuildIndex { get; init; }

    /// <summary>The home folder "~" stands for, as the core resolves it.</summary>
    public Func<string?> Home { get; init; } = () => null;

    /// <summary>How the home folder is shown on the Files page.</summary>
    public string HomeName { get; init; } = "Home folder";

    /// <summary>Whether a folder exists (a root that does not reads "Not found").</summary>
    public Func<string, bool> FolderExists { get; init; } = Directory.Exists;

    /// <summary>The plugins' secret settings, the same store the core's answers read; null without a core.</summary>
    public Flash.Kit.Secrets.PluginSecrets? PluginSecrets { get; init; }

    /// <summary>Clears the web panel's cookies, caches and site data; false when it could not. Null hides the button.</summary>
    public Func<Task<bool>>? ClearWebsiteData { get; init; }

    /// <summary>The Media Controller's switches (the tray player, the lyrics pane); null hides them.</summary>
    public Flash.Kit.NowPlaying.MediaPreferences? Media { get; init; }

    /// <summary>The Hyper key's diagnostics line (hook running, failed, off).</summary>
    public Func<string> HyperKeyStatus { get; init; } = () => "Off";

    /// <summary>Restarts the Hyper key's hook.</summary>
    public Action RestartHyperKey { get; init; } = () => { };

    /// <summary>The running Focus enforcement; null sends session commands to the core directly.</summary>
    public Flash.Kit.Focus.FocusController? Focus { get; init; }

    /// <summary>The local speech models; null hides their rows.</summary>
    public Flash.Kit.Dictation.WhisperModelManager? WhisperModels { get; init; }

    /// <summary>The whisper.cpp program Local Whisper would run, or null when none is installed.</summary>
    public Func<string?> LocalWhisperBinary { get; init; } = () => null;

    /// <summary>Copies text to the clipboard (a dictation from the history).</summary>
    public Action<string> CopyText { get; init; } = _ => { };

    /// <summary>Copies secret text using concealed/transient clipboard markers so clipboard history ignores it.</summary>
    public Action<string>? CopyConcealed { get; init; }

    /// <summary>Pastes text into the app in front (a dictation from the history).</summary>
    public Action<string> PasteText { get; init; } = _ => { };

    /// <summary>The shared Flash MCP Hub controller; null lets the settings page create one directly over the core.</summary>
    public Flash.Kit.Mcp.McpController? Mcp { get; init; }

    /// <summary>Opens the floating Flash MCP Hub window from Settings.</summary>
    public Action? OpenMcpHub { get; init; }

    /// <summary>Opens the Calendar window from Settings.</summary>
    public Action? OpenCalendarWindow { get; init; }

    /// <summary>Opens the in-launcher Plugin Store from Settings.</summary>
    public Action? OpenPluginStore { get; init; }

    /// <summary>The installed applications indexed by the app catalog, for the Commands page's Apps tab.</summary>
    public Func<IReadOnlyList<Flash.Kit.Apps.AppEntry>> InstalledApps { get; init; } = () => [];

    /// <summary>The cached PNG icon path for an installed app id, or null.</summary>
    public Func<string, string?> AppIconFile { get; init; } = _ => null;

    /// <summary>The shared Milestone M7 Studio controller; null lets the settings pages create one directly over the core.</summary>
    public Flash.Kit.Studio.StudioController? Studio { get; init; }

    /// <summary>Live feed coordinator for Root Search widget cards (System Monitor, Weather, Now Playing, Focus Timer).</summary>
    public Flash.Kit.Studio.WidgetLiveCoordinator? WidgetLive { get; init; }

    /// <summary>Notifies the app when the Settings → Widgets live preview becomes visible or hidden so feeds stay zero-idle.</summary>
    public Action<bool, Flash.Kit.Studio.WidgetsSnapshot?>? SetWidgetPreviewLive { get; init; }

    /// <summary>Whether the core failed to start and Settings is showing recovery controls.</summary>
    public bool IsCoreUnavailable { get; init; }

    /// <summary>The core start-up failure message shown in recovery mode, if any.</summary>
    public string? CoreStartError { get; init; }

    /// <summary>Whether the start-up failure was <c>DatabaseTooNew</c>.</summary>
    public bool IsDatabaseTooNew { get; init; }

    /// <summary>Switches the updater to Nightly to recover from a newer <c>flash.db</c>.</summary>
    public Action? SwitchToNightlyToRecover { get; init; }

    /// <summary>Opens the log folder from recovery mode.</summary>
    public Action? OpenLogs { get; init; }
}

/// <summary>The common part of every page model: the change event and the error line per control.</summary>
public abstract partial class PageModel(ICoreClient core) : ISettingsPageModel
{
    private readonly Dictionary<string, string> _errors = new(StringComparer.Ordinal);

    /// <summary>The core.</summary>
    protected ICoreClient Core { get; } = core;

    /// <inheritdoc />
    public event Action? Changed;

    /// <summary>Whether the model was released.</summary>
    public bool Disposed { get; private set; }

    /// <summary>The error line under <paramref name="control"/>, or null.</summary>
    public string? ErrorOf(string control) => _errors.GetValueOrDefault(control);

    /// <inheritdoc />
    public abstract void Reload();

    /// <summary>Runs a write for <paramref name="control"/>: its line clears on success, shows on failure.</summary>
    protected bool Write(string control, Action write)
    {
        var line = SettingErrors.Try(write);
        if (line is null)
        {
            _ = _errors.Remove(control);
        }
        else
        {
            _errors[control] = line;
        }
        Reload();
        return line is null;
    }

    /// <summary>Sets the error line of a control directly (a local check).</summary>
    protected void SetError(string control, string? line)
    {
        if (line is null)
        {
            _ = _errors.Remove(control);
        }
        else
        {
            _errors[control] = line;
        }
    }

    /// <summary>Reads a setting, or null when the core refuses.</summary>
    protected string? Read(string key)
    {
        try
        {
            return Core.GetSetting(key);
        }
        catch (Flash.Core.FlashException e)
        {
            AppLog.Warn($"setting not read kind={e.Kind}");
            return null;
        }
    }

    /// <summary>Tells the view to redraw.</summary>
    protected void RaiseChanged() => Changed?.Invoke();

    /// <inheritdoc />
    public void Dispose()
    {
        Disposed = true;
        Changed = null;
        Released();
        GC.SuppressFinalize(this);
    }

    /// <summary>Runs once when the page is dropped: a model that listens to an app-long source stops here.</summary>
    protected virtual void Released()
    {
    }
}
