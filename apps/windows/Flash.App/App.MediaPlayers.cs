using System.Diagnostics;
using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// "Show in player", the launch pills, the Sound settings link and the controller's entries in the actions
/// panel: the player of a track brought forward, an installed player opened, or the page where the user picks
/// the output device. The media sessions name only the app that plays, so the player's window is found by
/// that name.
/// </summary>
public partial class App
{
    private const string SoundSettingsFailed = "Sound settings could not be opened";
    private const string ExeSuffix = ".exe";

    private MediaHandoffGate? _mediaHandoff;

    // Every step out of Flash goes through the gate, so a test launch records it and never acts.
    private MediaHandoffGate MediaHandoff =>
        _mediaHandoff ??= new MediaHandoffGate(new AppMediaHandoff(this), Program.Switches.IsTestLaunch, line => _timing.Line(line));

    void IRowActionHost.ShowTrackInApp(string token) => ShowTrackInApp(token);

    // The target is picked while the panel still shows, so its own window is left out of the list.
    private void ShowTrackInApp(string token)
    {
        var entry = _nowPlaying?.Entries.FirstOrDefault(e => e.Record.Token == token);
        if (entry is null)
        {
            ((IActionHost)this).SetActionStatus(MediaPlayers.NotFoundMessage);
            return;
        }
        var sourceId = entry.Session.AppId;
        var installed = _catalog?.Entries ?? Enumerable.Empty<AppEntry>();
        var target = MediaPlayers.ShowTarget(sourceId, MediaPlayers.EntryFor(sourceId, installed), OpenMediaWindows(), IsProcessRunning);
        if (MediaHandoff.Show(target) is { } line)
        {
            ((IActionHost)this).SetActionStatus(line);
        }
    }

    // A launch pill opens its player the way the app list does: the panel hides and the app launches. A
    // desktop player that already runs is brought forward instead, or left alone when it has no window.
    private void LaunchPlayer(string appId)
    {
        var entry = _catalog?.Entries.FirstOrDefault(e => e.Id == appId);
        var target = entry is null ? new MediaShowTarget.Launch(appId) : MediaPlayers.LaunchTarget(entry, OpenMediaWindows(), IsProcessRunning);
        if (target is MediaShowTarget.Launch launch)
        {
            MediaHandoff.Launch(launch.AppId);
        }
        else if (MediaHandoff.Show(target) is { } line)
        {
            ((IActionHost)this).SetActionStatus(line);
        }
    }

    // While the actions panel is open the controller's keys stand down, so the panel's Ctrl entries answer
    // their own keys there; with the panel closed the controller answers them.
    private bool TryRunMediaControllerShortcut(Shortcut shortcut)
    {
        if (_actions is not { IsOpen: true } || _session is not { Scope: SearchScope.NowPlaying } || _media is null)
        {
            return false;
        }
        var intent = MediaPanelActions.PanelIntentOf(shortcut);
        if (intent == MediaKeyIntent.None)
        {
            return false;
        }
        HideActionsPanel();
        _ = MediaIntent(intent);
        return true;
    }

    // While the controller shows, the panel is its own list, as on the Mac, in place of the track row's
    // entries; the row's entries stay as they are everywhere else.
    private void AppendMediaControllerActions(ref List<RowAction>? extended)
    {
        if (_session is not { Scope: SearchScope.NowPlaying } || _media is not { } media)
        {
            return;
        }
        extended = MediaPanelActions.For(new MediaPanelState(media.Stage.IsPlaying, media.ShowsLyrics, MediaSettings.IsTrayEnabled));
    }

    private bool TryRunMediaControllerAction(RowAction action)
    {
        var intent = MediaPanelActions.IntentOf(action);
        if (intent == MediaKeyIntent.None)
        {
            return false;
        }
        HideActionsPanel();
        _ = MediaIntent(intent);
        return true;
    }

    // Settings opens while the panel still shows, since the launcher must be visible to the caller; the
    // panel hides once it opened, as for any action that moves to another app.
    private async Task OpenUriAsync(string uri)
    {
        bool opened;
        try
        {
            opened = await Windows.System.Launcher.LaunchUriAsync(new Uri(uri));
        }
        catch (Exception e)
        {
            AppLog.Warn($"settings link not opened hr=0x{e.HResult:X8}");
            opened = false;
        }
        if (opened)
        {
            ((IActionHost)this).HideForAction();
        }
        else
        {
            ((IActionHost)this).SetActionStatus(SoundSettingsFailed);
        }
    }

    // The open windows, frontmost first, each with the app id it carries and what its process says about
    // itself. Read only on a show, never while the surface merely draws.
    private List<MediaWindow> OpenMediaWindows()
    {
        var own = _window?.Handle ?? Windows.Win32.Foundation.HWND.Null;
        var processes = new SourceAppResolver();
        var windows = new List<MediaWindow>();
        var seen = new Dictionary<uint, (string? AppId, string? ExeName)>();
        foreach (var window in Win32WindowManager.EnumerateOpenWindows(own))
        {
            if (!seen.TryGetValue(window.ProcessId, out var process))
            {
                process = (processes.Aumid(window.ProcessId), processes.ExeName(window.ProcessId));
                seen[window.ProcessId] = process;
            }
            windows.Add(new MediaWindow(window.Token, process.AppId, process.ExeName) { WindowAppId = WindowAppId.Of(window.Token) });
        }
        return windows;
    }

    // Whether a process runs from a file with this name ("Spotify.exe"); the process list names it without
    // the extension.
    private static bool IsProcessRunning(string exeName)
    {
        var name = exeName.EndsWith(ExeSuffix, StringComparison.OrdinalIgnoreCase) ? exeName[..^ExeSuffix.Length] : exeName;
        Process[] found;
        try
        {
            found = Process.GetProcessesByName(name);
        }
        catch (Exception e)
        {
            AppLog.Warn($"process list not read hr=0x{e.HResult:X8}");
            return false;
        }
        foreach (var process in found)
        {
            process.Dispose();
        }
        return found.Length > 0;
    }

    private sealed class AppMediaHandoff(App app) : IMediaHandoff
    {
        // The panel hid before the switch, so a refusal brings it back with the line, as a failed action does.
        public void FocusWindow(string token)
        {
            var host = (IActionHost)app;
            host.HideForAction();
            if (Win32WindowManager.FocusWindow(token) is { } refused)
            {
                host.SetActionStatus(refused);
                if (app._timers is { } timers)
                {
                    ActionExecutor.ReShowFailure(host, timers, refused);
                }
            }
        }

        public void OpenApp(string appId) => app.OpenApp(appId);

        public void OpenUri(string uri) => _ = app.OpenUriAsync(uri);
    }
}
