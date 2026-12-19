using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.NowPlaying;

namespace Flash.App;

/// <summary>The Now Playing scope's feed from the system's media sessions, and the plugin calls on them.</summary>
public partial class App
{
    private GsmtcMediaSessions? _mediaSessions;
    private NowPlayingFeed? _nowPlaying;
    private ISystemCommandRunner? _systemRunner;

    private GsmtcMediaSessions MediaSessions => _mediaSessions ??= new GsmtcMediaSessions();

    // Built after the session, before the plugin host calls answer: the scope follows the session's
    // own Changed, which every enter, leave and hide raises.
    private void StartNowPlaying()
    {
        if (_core is not { } core || _session is not { } session || _window is not { } window)
        {
            return;
        }
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var record = Program.Switches.IsTestLaunch && Program.Switches.RecordSystemCommands;
        _nowPlaying = new NowPlayingFeed(
            MediaSessions,
            records => _core?.SetNowPlaying(records),
            id => _catalog?.Find(id)?.Name,
            work => queue.TryEnqueue(() => work()),
            name => _systemRunner?.Run(name, _ => { }),
            record ? line => _timing.Line(line) : null);
        _nowPlaying.Updated += () =>
        {
            if (_session?.Scope == SearchScope.NowPlaying)
            {
                _window?.StatusChanged();
            }
        };
        session.Changed += () =>
        {
            _nowPlaying?.ScopeChanged(session.Scope);
            // An open scope moves the controller on with each read; a closed one stops it here.
            if (_nowPlaying is { IsOpen: false } closed)
            {
                MediaRead(closed);
            }
        };
        StartMediaController(queue, window, _nowPlaying);
        StartNowPlayingTray(queue, _nowPlaying);
        var otherEmptyLine = window.ScopeEmptyLine;
        window.ScopeEmptyLine = () => session.Scope == SearchScope.NowPlaying && _nowPlaying is { } feed ? feed.EmptyLine : otherEmptyLine();
    }

    void IActionPerformers.TogglePlayback(string token, Action<string?> done)
    {
        if (_nowPlaying is { } feed)
        {
            feed.Perform(token, MediaCommand.Toggle, done);
            return;
        }
        done(null);
    }

    void IRowActionHost.PerformTrack(MediaCommand command, string token)
    {
        // As with Enter on a track, the panel hides before the player is told.
        ((IActionHost)this).HideForAction();
        _nowPlaying?.Perform(token, command, line => ((IActionHost)this).SetActionStatus(line));
    }

    private Task<NowPlayingInfo?> PluginNowPlaying() =>
        _nowPlaying is { } feed ? feed.CurrentAsync() : Task.FromResult<NowPlayingInfo?>(null);

    private Task<bool> PluginNowPlayingCommand(MediaCommand command) =>
        _nowPlaying is { } feed ? feed.CommandCurrentAsync(command) : Task.FromResult(false);

    // A plugin's command with no session to take it: the media key, through the same runner as the
    // core's system commands, so a recording launch records it instead. Plugin calls arrive on the
    // thread pool; the runner is driven from the UI thread like every other system command.
    private bool PluginMediaKey(Microsoft.UI.Dispatching.DispatcherQueue queue, string name) =>
        _systemRunner is { } runner && queue.TryEnqueue(() => runner.Run(name, _ => { }));

    // Reads the sessions once for the harness: whether this package may read them at all, and how many
    // there are. Counts and the HRESULT only; no command is sent.
    private async Task ProbeMediaSessionsAsync()
    {
        var read = await MediaSessions.ReadAsync();
        var playing = read.Sessions.Count(s => s.State == MediaPlaybackState.Playing);
        var current = read.Sessions.Count(s => s.IsCurrent);
        _timing.Line($"probe media sessions={read.Sessions.Count} playing={playing} current={current} hr=0x{read.HResult:X8}");
    }
}
