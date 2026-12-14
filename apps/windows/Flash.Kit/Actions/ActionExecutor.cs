using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Actions;

/// <summary>Where an action came from: the panel (Enter, Ctrl+Enter, a click, the actions panel) or a
/// command hotkey with the panel hidden.</summary>
public enum ActionOrigin
{
    /// <summary>The launcher panel.</summary>
    Panel,
    /// <summary>A command hotkey.</summary>
    CommandHotkey,
}

/// <summary>The launcher side the executor drives; the app implements it and the tests fake it.</summary>
public interface IActionHost
{
    /// <summary>Hides the panel before the action runs.</summary>
    void HideForAction();

    /// <summary>Switches the panel to the clipboard scope; from a hotkey it opens the panel in it first.</summary>
    void ShowClipboardScope(bool openPanel);

    /// <summary>Switches the panel to a named non-root scope (clipboard, files, calculator, snippets, quicklinks).</summary>
    void ShowScope(SearchScope scope, bool openPanel)
    {
        if (scope == SearchScope.Clipboard)
        {
            ShowClipboardScope(openPanel);
        }
    }

    /// <summary>Switches the panel to a named non-root scope with an initial search query.</summary>
    void ShowScope(SearchScope scope, bool openPanel, string initialText) => ShowScope(scope, openPanel);

    /// <summary>Replaces the search field text in the current scope and runs a search.</summary>
    void SetQuery(string query)
    {
    }

    /// <summary>Switches the panel to an installed plugin's scope with an optional initial query.</summary>
    void ShowPluginScope(string pluginId, bool openPanel, string initialText = "")
    {
    }

    /// <summary>Opens pushed plugin page <paramref name="pageNo"/> (0 closes pages and returns to scope rows).</summary>
    void ShowPluginPage(string pluginId, uint pageNo)
    {
    }

    /// <summary>Shows a transient status line inside the panel while keeping the panel open.</summary>
    void ShowInlineMessage(string line)
    {
    }

    /// <summary>Enters StoreSource scope for <paramref name="pluginId"/>.</summary>
    void ShowStoreSource(string pluginId) => ShowScope(SearchScope.StoreSource, openPanel: false, pluginId);

    /// <summary>Prompts for a plugin folder, prepares a publish draft, and opens StorePublish.</summary>
    void PublishPlugin()
    {
    }

    /// <summary>Shows the panel again, through the usual show path, with <paramref name="line"/> as its message.</summary>
    void ReShowWithMessage(string line);

    /// <summary>Whether the panel holds the foreground.</summary>
    bool PanelHasForeground { get; }

    /// <summary>Hides a re-shown panel that never got the foreground.</summary>
    void HideReShown();

    /// <summary>The line the tray menu and the next show carry; null clears it.</summary>
    void SetActionStatus(string? line);

    /// <summary>Whether a plugin's rows or one of its pushed pages is on screen in the panel.</summary>
    bool InPluginSurface => false;

    /// <summary>Shows a short line in the panel's toast slot, in the failure tone when <paramref name="failed"/>.</summary>
    void ShowPanelToast(string line, bool failed)
    {
    }

    /// <summary>Opens <paramref name="url"/> in the launcher's web panel, titled <paramref name="initialTitle"/> until the
    /// page names itself; the launcher stays, and shows first when it was hidden. The core sends it only while its web
    /// panel feature is on.</summary>
    void OpenWebPanel(string url, string initialTitle)
    {
    }
}

/// <summary>What each action kind does in the app; each returns its failure line, or null.</summary>
public interface IActionPerformers
{
    /// <summary>Opens an app by its launch value.</summary>
    void OpenApp(string id);

    /// <summary>Opens a file.</summary>
    string? OpenFile(string path);

    /// <summary>Shows a file selected in File Explorer.</summary>
    string? RevealFile(string path);

    /// <summary>Opens an absolute URL; false when the shell refused it.</summary>
    bool OpenUrl(Uri url);

    /// <summary>Copies text for the user (kept on the clipboard); <paramref name="done"/> gets the failure line or null, on the UI thread, once the
    /// clipboard work has finished.</summary>
    void CopyText(string text, Action<string?> done);

    /// <summary>Copies a secret kept out of every clipboard history and cleared after a timeout while the
    /// clipboard still holds it; <paramref name="done"/> gets the failure line or null, on the UI thread, once
    /// the clipboard work has finished. No default: falling back to an ordinary copy would leak the secret.</summary>
    void CopyConcealed(string text, Action<string?> done);

    /// <summary>Pastes text into the front app and restores the clipboard after; <paramref name="done"/> gets the failure line or null, on the UI thread, once the
    /// clipboard work has finished.</summary>
    void PasteText(string text, Action<string?> done);

    /// <summary>Pastes a calculator answer into the front app; <paramref name="done"/> gets the failure line or null, on the UI thread, once the
    /// clipboard work has finished.</summary>
    void PasteCalcResult(string text, Action<string?> done);

    /// <summary>Pastes a clip in all its formats; <paramref name="done"/> gets the failure line or null, on the UI thread, once the
    /// clipboard work has finished.</summary>
    void PasteClip(string id, Action<string?> done);

    /// <summary>Copies a clip in all its formats; <paramref name="done"/> gets the failure line or null, on the UI thread, once the
    /// clipboard work has finished.</summary>
    void CopyClip(string id, Action<string?> done);

    /// <summary>Opens the settings window.</summary>
    void OpenSettings();

    /// <summary>Opens the settings window focused on the Plugins page for <paramref name="pluginId"/>.</summary>
    void OpenPluginSettings(string pluginId) => OpenSettings();
    /// <summary>Runs a host-provided native tool command (`FlashCommand`) by name.</summary>
    void RunHostTool(string name) { }

    /// <summary>Freezes the screen for an area capture: the editor, or with <paramref name="isInstantCopy"/>
    /// a copy as soon as the area is picked.</summary>
    void StartQuickCapture(bool isInstantCopy) { }

    /// <summary>Opens What's New and marks it seen.</summary>
    void ShowWhatsNew();

    /// <summary>Quits Flash.</summary>
    void Quit();

    /// <summary>Rescans the app list.</summary>
    void ReloadApps();

    /// <summary>Renders and pastes a snippet template into the front app.</summary>
    void PasteSnippet(string template, Action<string?> done) => PasteText(template, done);

    /// <summary>Renders and copies a snippet template to the clipboard.</summary>
    void CopySnippet(string template, Action<string?> done) => CopyText(template, done);

    /// <summary>Renders and opens a quicklink by its decimal id.</summary>
    string? OpenQuicklink(string id) => null;

    /// <summary>Opens a file or URL with a specific app.</summary>
    string? OpenWith(string launch, string target) => OpenFile(target);

    /// <summary>Asks a process to quit or force-quits it.</summary>
    string? EndProcess(string id, bool force) => null;

    /// <summary>Sets the default audio output or input device.</summary>
    string? SetAudioDevice(string direction, string uid) => null;

    /// <summary>Reconciles timers after a timer state change.</summary>
    void TimersChanged()
    {
    }

    /// <summary>Places the front window using a window management command.</summary>
    string? PlaceWindow(string command) => null;

    /// <summary>Creates a plugin from <paramref name="templateId"/> and <paramref name="name"/>.</summary>
    void CreatePlugin(string templateId, string name, Action<string?> done) => done(null);

    /// <summary>Applies a saved window layout by id.</summary>
    string? ApplyWindowLayout(string id) => null;

    /// <summary>Brings an open window to the front by its opaque token.</summary>
    string? FocusWindow(string token) => null;

    /// <summary>Runs a menu item of the app that was in front, by the token the menu items feed gave it.</summary>
    void PressMenuItem(string token, Action<string?> done) => done("Menu items are not available");

    /// <summary>Connects or disconnects a paired Bluetooth device.</summary>
    string? SetBluetoothConnection(bool connect, string address) => null;

    /// <summary>Joins a Wi-Fi network by SSID.</summary>
    string? JoinWifiNetwork(string ssid) => null;

    /// <summary>Requests OS permission for Wi-Fi network names.</summary>
    string? AllowWifiNames() => null;

    /// <summary>Opens the Calendar window, at the event <paramref name="eventKey"/> names when it is not empty.</summary>
    void OpenCalendarWindow(string eventKey)
    {
    }

    /// <summary>Opens or focuses the floating Notes &amp; Tasks window at <paramref name="target"/> (a note id,
    /// <c>new</c>, <c>tab:tasks</c>, <c>task:&lt;id&gt;</c> or empty).</summary>
    void OpenNotesWindow(string target)
    {
    }

    /// <summary>Opens today's note in the Notes &amp; Tasks window, creating it when missing (<c>notes.daily</c>).</summary>
    void OpenDailyNote() => OpenNotesWindow("");

    /// <summary>Captures every visible window into a new numbered layout (<c>windows.save_layout</c>).</summary>
    void SaveWindowLayout()
    {
    }

    /// <summary>Opens Settings where Auto-Quit lives (<c>apps.auto_quit</c>).</summary>
    void OpenAutoQuitSettings() => OpenSettings();

    /// <summary>Plays or pauses the Now Playing track whose token is <paramref name="token"/>;
    /// <paramref name="done"/> gets the failure line or null, on the UI thread.</summary>
    void TogglePlayback(string token, Action<string?> done) => done(null);

    /// <summary>Focuses a browser tab (for <c>ext_focus\n...</c> payloads, raises the matching browser window without double-opening the URL).</summary>
    string? FocusBrowserTab(string payload) => null;
}

/// <summary>
/// The one place a core action is performed (UI thread). The panel hides first, then the action runs,
/// except a sub-list, which keeps the panel and changes its scope. A failure after the hide shows the
/// panel again with the line, or, when that panel never gets the foreground, leaves the line in the tray.
/// </summary>
public sealed class ActionExecutor(IActionHost host, IActionPerformers performers, ISystemCommandRunner runner, IUiTimers timers)
{
    /// <summary>How long a re-shown panel may take to become the foreground.</summary>
    public static readonly TimeSpan ReShowLimit = TimeSpan.FromMilliseconds(500);

    private FlashActionKind? _failedKind;
    private bool _goneShown;

    /// <summary>
    /// A command hotkey's item is gone: the line stays in the tray until the next run that succeeds,
    /// whatever its kind, since no run of the gone item can ever clear it.
    /// </summary>
    public void ReportGone(string line)
    {
        _failedKind = null;
        _goneShown = true;
        host.SetActionStatus(line);
    }

    /// <summary>The line a copy shows when it keeps the panel or the launcher is hidden: the core sends no
    /// words for a copy that worked.</summary>
    public const string CopiedText = "Copied";

    /// <summary>Reload Apps' line once its rescan is applied: the number of apps the launcher now lists.</summary>
    public static string FoundAppsText(int count) => count == 1 ? "Found 1 app" : $"Found {count} apps";

    /// <summary>A Flash command that finished later with a line to show (Reload Apps' count). The line goes to
    /// the tray status and the next show like a failure's, with no re-show, and the next run of a Flash
    /// command clears it.</summary>
    public void ReportFinished(string line)
    {
        _failedKind = FlashActionKind.FlashCommand;
        _goneShown = false;
        host.SetActionStatus(line);
    }

    /// <summary>Performs <paramref name="action"/>; its kind alone decides the route. <paramref name="rowTitle"/> is the
    /// picked row's title, which a web page shows until it loads its own.</summary>
    public void Perform(FlashAction action, ActionOrigin origin, string rowTitle = "")
    {
        switch (action.Kind)
        {
            case FlashActionKind.None:
                return;
            case FlashActionKind.ShowList:
                if (ParseScopeName(action.Argument) is { } listScope)
                {
                    host.ShowScope(listScope, origin == ActionOrigin.CommandHotkey);
                }
                else
                {
                    AppLog.Info("list not known");
                }
                return;
            case FlashActionKind.SearchList:
                {
                    var nl = action.Argument.IndexOf('\n');
                    var name = nl < 0 ? action.Argument : action.Argument[..nl];
                    var query = nl < 0 ? "" : action.Argument[(nl + 1)..];
                    if (ParseScopeName(name) is { } searchScope)
                    {
                        host.ShowScope(searchScope, origin == ActionOrigin.CommandHotkey, query);
                    }
                    else
                    {
                        AppLog.Info("search list not known");
                    }
                    return;
                }
            case FlashActionKind.SetQuery:
                host.SetQuery(action.Argument);
                return;
            case FlashActionKind.OpenPlugin:
                {
                    var nl = action.Argument.IndexOf('\n');
                    var pluginId = nl < 0 ? action.Argument : action.Argument[..nl];
                    var query = nl < 0 ? "" : action.Argument[(nl + 1)..];
                    if (pluginId.Length > 0)
                    {
                        host.ShowPluginScope(pluginId, origin == ActionOrigin.CommandHotkey, query);
                    }
                    else
                    {
                        AppLog.Info("open plugin missing id");
                    }
                    return;
                }
            case FlashActionKind.ShowPage:
                {
                    var nl = action.Argument.IndexOf('\n');
                    var pluginId = nl < 0 ? action.Argument : action.Argument[..nl];
                    var pageText = nl < 0 ? "0" : action.Argument[(nl + 1)..];
                    if (pluginId.Length > 0 && uint.TryParse(pageText, out var pageNo))
                    {
                        host.ShowPluginPage(pluginId, pageNo);
                    }
                    else
                    {
                        AppLog.Info("show page malformed");
                    }
                    return;
                }
            case FlashActionKind.Pending:
                return;
            case FlashActionKind.ShowMessage:
                host.ShowInlineMessage(action.Argument);
                return;
            case FlashActionKind.StoreTask:
                if (action.Argument.Length > 0)
                {
                    host.ShowInlineMessage(action.Argument);
                }
                return;
            case FlashActionKind.OpenStoreSource:
                host.ShowStoreSource(action.Argument);
                return;
            case FlashActionKind.OpenWebPanel:
                host.OpenWebPanel(action.Argument, rowTitle);
                return;
            case FlashActionKind.PublishPlugin:
                host.PublishPlugin();
                return;
            case FlashActionKind.CreatePlugin:
                {
                    var nl = action.Argument.IndexOf('\n');
                    var templateId = nl < 0 ? action.Argument : action.Argument[..nl];
                    var name = nl < 0 ? "" : action.Argument[(nl + 1)..];
                    host.HideForAction();
                    performers.CreatePlugin(templateId, name, line => Finish(action.Kind, line, origin));
                    return;
                }
            case FlashActionKind.System:
                host.HideForAction();
                runner.Run(action.Argument, line => Finish(action.Kind, line, origin));
                return;
            default:
                break;
        }
        if (!Enum.IsDefined(action.Kind))
        {
            AppLog.Info($"action kind={(uint)action.Kind} not known");
            return;
        }
        if (KeepsPanel(action.Kind, origin))
        {
            Run(action, line => FinishInPanel(action.Kind, line));
            return;
        }
        host.HideForAction();
        Run(action, line => Finish(action.Kind, line, origin));
    }

    // A plugin studio's copy keeps the launcher open, so the next copy or edit is one key away; every
    // other copy (clipboard history, calculator, the root) still hides at once. Image and file copies have
    // no route here yet, so they are not kept: a kept panel would announce a copy that never happened.
    private bool KeepsPanel(FlashActionKind kind, ActionOrigin origin) =>
        kind == FlashActionKind.CopyText && origin == ActionOrigin.Panel && host.InPluginSurface;

    // The panel never hid, so a failure is shown in it rather than through a re-show.
    private void FinishInPanel(FlashActionKind kind, string? line)
    {
        if (line is null)
        {
            if (_failedKind == kind || _goneShown)
            {
                _failedKind = null;
                _goneShown = false;
                host.SetActionStatus(null);
            }
            host.ShowPanelToast(CopiedText, failed: false);
            return;
        }
        AppLog.Info($"action failed kind={(uint)kind}");
        host.ShowPanelToast(line, failed: true);
    }

    /// <summary>A copy the PDF studio makes: the panel stays open over the studio, as a plugin row's copy does.</summary>
    public void CopyTextInPanel(string text) => Perform(new FlashAction(FlashActionKind.CopyText, text), ActionOrigin.Panel);

    /// <summary>The PDF studio's original file shown in File Explorer; the panel hides like any reveal.</summary>
    public void RevealPath(string path) => Perform(new FlashAction(FlashActionKind.RevealFile, path), ActionOrigin.Panel);

    /// <summary>The PDF studio's original file opened in its default app; the panel hides like any open.</summary>
    public void OpenPath(string path) => Perform(new FlashAction(FlashActionKind.OpenFile, path), ActionOrigin.Panel);

    /// <summary>A row's Copy Name entry: the panel hides, then the title is copied like any copy.</summary>
    public void CopyName(string title)
    {
        host.HideForAction();
        performers.CopyText(title, line => Finish(FlashActionKind.CopyText, line, ActionOrigin.Panel));
    }

    /// <summary>Ctrl+Enter on an app row: its file is shown in File Explorer. A packaged app has no file
    /// of its own to show, so nothing happens for it.</summary>
    public void RevealApp(string? path)
    {
        if (string.IsNullOrEmpty(path))
        {
            AppLog.Info("show app file: none known");
            return;
        }
        host.HideForAction();
        Finish(FlashActionKind.RevealFile, performers.RevealFile(path), ActionOrigin.Panel);
    }

    private void Run(FlashAction action, Action<string?> done)
    {
        var arg = action.Argument;
        switch (action.Kind)
        {
            case FlashActionKind.OpenApp:
                performers.OpenApp(arg);
                done(null);
                return;
            case FlashActionKind.OpenFile:
                done(performers.OpenFile(arg));
                return;
            case FlashActionKind.RevealFile:
                done(performers.RevealFile(arg));
                return;
            case FlashActionKind.OpenUrl:
                done(Uri.TryCreate(arg, UriKind.Absolute, out var url) && performers.OpenUrl(url) ? null : "That link could not be opened");
                return;
            case FlashActionKind.CopyText:
                performers.CopyText(arg, done);
                return;
            case FlashActionKind.CopyConcealed:
                performers.CopyConcealed(arg, done);
                return;
            case FlashActionKind.PasteText:
                performers.PasteText(arg, done);
                return;
            case FlashActionKind.PasteCalcResult or FlashActionKind.PasteResult:
                performers.PasteCalcResult(arg, done);
                return;
            case FlashActionKind.PasteClip or FlashActionKind.PasteClipPlain or FlashActionKind.PasteClipUnrecorded:
                performers.PasteClip(arg, done);
                return;
            case FlashActionKind.PasteClipAs:
                {
                    var nl = arg.IndexOf('\n');
                    var clipId = nl < 0 ? arg : arg[..nl];
                    performers.PasteClip(clipId, done);
                    return;
                }
            case FlashActionKind.ShowQrCode:
                performers.CopyText(arg, done);
                return;
            default:
                RunOnSystem(action, done);
                return;
        }
    }

    // The kinds that act on the machine, its devices and windows, or the app's own windows.
    private void RunOnSystem(FlashAction action, Action<string?> done)
    {
        var arg = action.Argument;
        switch (action.Kind)
        {
            case FlashActionKind.QuitProcess or FlashActionKind.ForceQuitProcess:
                done(performers.EndProcess(arg, action.Kind == FlashActionKind.ForceQuitProcess));
                return;
            case FlashActionKind.SetAudioDevice:
                {
                    var nl = arg.IndexOf('\n');
                    var direction = nl < 0 ? "output" : arg[..nl];
                    var uid = nl < 0 ? arg : arg[(nl + 1)..];
                    done(performers.SetAudioDevice(direction, uid));
                    return;
                }
            case FlashActionKind.TimersChanged:
                performers.TimersChanged();
                done(null);
                return;
            case FlashActionKind.Window:
                done(performers.PlaceWindow(arg));
                return;
            case FlashActionKind.WindowLayout:
                done(performers.ApplyWindowLayout(arg));
                return;
            case FlashActionKind.FocusWindow:
                done(performers.FocusWindow(arg));
                return;
            case FlashActionKind.PressMenuItem:
                performers.PressMenuItem(arg, done);
                return;
            case FlashActionKind.BrowserTab:
                done(performers.FocusBrowserTab(arg));
                return;
            case FlashActionKind.SetBluetoothConnection:
                {
                    var nl = arg.IndexOf('\n');
                    var verb = nl < 0 ? "connect" : arg[..nl];
                    var addr = nl < 0 ? arg : arg[(nl + 1)..];
                    done(performers.SetBluetoothConnection(verb == "connect", addr));
                    return;
                }
            case FlashActionKind.JoinWifiNetwork:
                done(performers.JoinWifiNetwork(arg));
                return;
            case FlashActionKind.AllowWifiNames:
                done(performers.AllowWifiNames());
                return;
            case FlashActionKind.TogglePlayback:
                performers.TogglePlayback(arg, done);
                return;
            case FlashActionKind.HidePanel:
                done(null);
                return;
            case FlashActionKind.CopyClip:
                performers.CopyClip(arg, done);
                return;
            case FlashActionKind.PasteSnippet:
                performers.PasteSnippet(arg, done);
                return;
            case FlashActionKind.CopySnippet:
                performers.CopySnippet(arg, done);
                return;
            case FlashActionKind.OpenQuicklink:
                done(performers.OpenQuicklink(arg));
                return;
            case FlashActionKind.OpenWith:
                {
                    var nl = arg.IndexOf('\n');
                    var launch = nl < 0 ? "" : arg[..nl];
                    var target = nl < 0 ? arg : arg[(nl + 1)..];
                    done(performers.OpenWith(launch, target));
                    return;
                }
            case FlashActionKind.OpenPluginSettings:
                performers.OpenPluginSettings(arg);
                done(null);
                return;
            case FlashActionKind.OpenCalendarWindow:
                performers.OpenCalendarWindow(arg);
                done(null);
                return;
            case FlashActionKind.OpenFlashNotesWindow:
                performers.OpenNotesWindow(arg);
                done(null);
                return;
            case FlashActionKind.FlashCommand:
                FlashCommand(arg);
                done(null);
                return;
            case FlashActionKind.RunProgram:
                RunProgram(arg);
                done(null);
                return;
            default:
                done(null);
                return;
        }
    }

    private static SearchScope? ParseScopeName(string name) => name switch
    {
        "clipboard" => SearchScope.Clipboard,
        "files" => SearchScope.Files,
        "calculator" => SearchScope.Calculator,
        "snippets" => SearchScope.Snippets,
        "quicklinks" => SearchScope.Quicklinks,
        "emoji" => SearchScope.Emoji,
        "downloads" => SearchScope.Downloads,
        "recent_files" => SearchScope.RecentFiles,
        "processes" => SearchScope.Processes,
        "audio_output" => SearchScope.AudioOutput,
        "audio_input" => SearchScope.AudioInput,
        "timers" => SearchScope.Timers,
        "text" => SearchScope.Text,
        "open_windows" => SearchScope.OpenWindows,
        "menu_items" => SearchScope.MenuItems,
        "monitor" => SearchScope.Monitor,
        "ip_addresses" => SearchScope.IpAddresses,
        "bluetooth" => SearchScope.Bluetooth,
        "wifi" => SearchScope.Wifi,
        "projects" => SearchScope.Projects,
        "obsidian" => SearchScope.Obsidian,
        "output" => SearchScope.Output,
        "packages" => SearchScope.Packages,
        "onepassword" => SearchScope.OnePassword,
        "bitwarden" => SearchScope.Bitwarden,
        "store" => SearchScope.Store,
        "store-source" => SearchScope.StoreSource,
        "store-publish" => SearchScope.StorePublish,
        "plugin-templates" => SearchScope.PluginTemplates,
        "browser-history" => SearchScope.BrowserHistory,
        "bookmarks" => SearchScope.Bookmarks,
        "web-history" => SearchScope.WebHistory,
        "now_playing" => SearchScope.NowPlaying,
        "screenshots" => SearchScope.Screenshots,
        "calendar" => SearchScope.Calendar,
        "flash_notes" => SearchScope.FlashNotes,
        "flash_tasks" => SearchScope.FlashTasks,
        "folder_browse" => SearchScope.FolderBrowse,
        "large_files" => SearchScope.LargeFiles,
        "git_repos" => SearchScope.GitRepos,
        "ssh_hosts" => SearchScope.SshHosts,
        "dev_tester" => SearchScope.DevTester,
        "file_buffer" => SearchScope.FileBuffer,
        "batch_rename" => SearchScope.BatchRename,
        "docker" => SearchScope.Docker,
        "paste_stack" => SearchScope.PasteStack,
        "workspaces" => SearchScope.Workspaces,
        "shortcut_cheatsheet" => SearchScope.ShortcutCheatsheet,
        "otp" => SearchScope.Otp,
        "hyper_key" => SearchScope.HyperKey,
        "image_tools" => SearchScope.ImageTools,
        "disk_cache" => SearchScope.DiskCacheHunter,
        "file_hash" => SearchScope.FileHash,
        "folder_rules" => SearchScope.FolderRules,
        "lan_drop" => SearchScope.LanDrop,
        "hosts_profiles" => SearchScope.HostsProfiles,
        "env_manager" => SearchScope.EnvManager,
        "duplicate_finder" => SearchScope.DuplicateFinder,
        "desktop_tidy" => SearchScope.DesktopTidy,
        "startup_services" => SearchScope.StartupServices,
        "archive_inspector" => SearchScope.ArchiveInspector,
        "app_leftovers" => SearchScope.AppLeftovers,
        "cert_inspector" => SearchScope.CertInspector,
        "folder_templates" => SearchScope.FolderTemplates,
        "password_audit" => SearchScope.PasswordAudit,
        "dir_compare" => SearchScope.DirCompare,
        "gitignore_gen" => SearchScope.GitignoreGen,
        "markdown_tools" => SearchScope.MarkdownTools,
        "subnet_calc" => SearchScope.SubnetCalc,
        "env_diff" => SearchScope.EnvDiff,
        "http_inspector" => SearchScope.HttpInspector,
        _ => null,
    };

    // The header lets the app ignore a name it does not know.
    private void FlashCommand(string name)
    {
        switch (name)
        {
            case "settings":
            case "settings:integrations":
                performers.OpenSettings();
                break;
            case "whats_new":
                performers.ShowWhatsNew();
                break;
            case "quit":
                performers.Quit();
                break;
            case "reload_apps":
                performers.ReloadApps();
                break;
            case "notes_daily":
                performers.OpenDailyNote();
                break;
            case "windows_save_layout":
                performers.SaveWindowLayout();
                break;
            case "auto_quit_settings":
                performers.OpenAutoQuitSettings();
                break;
            default:
                performers.RunHostTool(name);
                break;
        }
    }

    // The core's capture plugin is macOS-only, so Windows answers these two keys itself; every other
    // program key is still not run here.
    private void RunProgram(string key)
    {
        switch (key)
        {
            case "capture:area":
                performers.StartQuickCapture(isInstantCopy: false);
                break;
            case "capture:copy":
                performers.StartQuickCapture(isInstantCopy: true);
                break;
        }
    }

    private void Finish(FlashActionKind kind, string? line, ActionOrigin origin)
    {
        if (line is null)
        {
            if (_failedKind == kind || _goneShown)
            {
                _failedKind = null;
                _goneShown = false;
                host.SetActionStatus(null);
            }
            return;
        }
        _failedKind = kind;
        _goneShown = false;
        AppLog.Info($"action failed kind={(uint)kind}");
        host.SetActionStatus(line);
        if (origin == ActionOrigin.CommandHotkey)
        {
            return;
        }
        ReShowFailure(host, timers, line);
    }

    /// <summary>A step that hid the panel failed: the panel shows again with <paramref name="line"/>, or,
    /// when it never gets the foreground, hides again and leaves the line in the tray.</summary>
    public static void ReShowFailure(IActionHost host, IUiTimers timers, string line)
    {
        ArgumentNullException.ThrowIfNull(host);
        ArgumentNullException.ThrowIfNull(timers);
        host.ReShowWithMessage(line);
        _ = timers.Once(ReShowLimit, () =>
        {
            if (!host.PanelHasForeground)
            {
                host.HideReShown();
            }
        });
    }

    /// <summary>The page a show-page action posted outside any plugin scope opens for <paramref name="owner"/>
    /// (0 when the stack closed), or null when the action is not one of the owner's pages. The calendar's
    /// event forms arrive this way, and only this file names action kinds.</summary>
    public static uint? PostedPageOf(FlashAction action, string owner)
    {
        if (action.Kind != FlashActionKind.ShowPage)
        {
            return null;
        }
        var nl = action.Argument.IndexOf('\n');
        return nl > 0
            && string.Equals(action.Argument[..nl], owner, StringComparison.Ordinal)
            && uint.TryParse(action.Argument[(nl + 1)..], out var pageNo)
                ? pageNo
                : null;
    }

    /// <summary>The line a posted message action shows, or null when the action is not a message.</summary>
    public static string? PostedMessageOf(FlashAction action) => action.Kind == FlashActionKind.ShowMessage ? action.Argument : null;
}
