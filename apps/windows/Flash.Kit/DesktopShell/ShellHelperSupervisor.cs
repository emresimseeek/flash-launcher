using System.Text;

namespace Flash.Kit.DesktopShell;

/// <summary>When a crashed shell helper is started again: after 1 s, 2 s and 4 s, at most three times in any
/// 60 s; a fourth crash inside the window turns the helper off for this run.</summary>
public sealed class ShellHelperRestartPolicy
{
    /// <summary>The window the restarts are counted in.</summary>
    public static readonly TimeSpan Window = TimeSpan.FromSeconds(60);

    /// <summary>The most restarts inside <see cref="Window"/>.</summary>
    public const int MaxRestarts = 3;

    private static readonly TimeSpan[] _backoff = [TimeSpan.FromSeconds(1), TimeSpan.FromSeconds(2), TimeSpan.FromSeconds(4)];
    private readonly List<DateTimeOffset> _restarts = [];

    /// <summary>The wait before the next start after a crash at <paramref name="now"/>, or null to give up.</summary>
    public TimeSpan? NextDelay(DateTimeOffset now)
    {
        _ = _restarts.RemoveAll(t => now - t >= Window);
        if (_restarts.Count >= MaxRestarts)
        {
            return null;
        }
        var delay = _backoff[_restarts.Count];
        _restarts.Add(now);
        return delay;
    }
}

/// <summary>Where the shell helper is in its life.</summary>
public enum ShellHelperPhase
{
    /// <summary>Not running (never started, quit, or waiting for a restart).</summary>
    Stopped,

    /// <summary>Started; the handshake is not done.</summary>
    Starting,

    /// <summary>The helper applied the first <c>config</c>.</summary>
    Ready,

    /// <summary><c>quit</c> was sent; the exit is expected.</summary>
    Stopping,

    /// <summary>It crashed too often; it stays off for this run.</summary>
    GaveUp,
}

/// <summary>What to do after the helper exited.</summary>
public enum ShellHelperExitAction
{
    /// <summary>The exit was asked for; nothing to do.</summary>
    None,

    /// <summary>Start it again after the delay.</summary>
    Restart,

    /// <summary>Leave it off and tell the user.</summary>
    GiveUp,
}

/// <summary>The decision after an exit.</summary>
public readonly record struct ShellHelperExit(ShellHelperExitAction Action, TimeSpan Delay);

/// <summary>
/// The host's side of one shell helper, without the process: the handshake (<c>hello</c> answered with
/// <c>config</c>, then <c>ready</c>), the liveness ping, the clean quit and the crash restarts. The app's
/// <c>FlashShellHost</c> owns the process and the job and feeds this every line and every exit; every method
/// returns the lines to send.
/// </summary>
public sealed class ShellHelperSupervisor(string? journalPath, ShellHelperRestartPolicy? policy = null)
{
    private readonly ShellHelperRestartPolicy _policy = policy ?? new ShellHelperRestartPolicy();
    private ulong _lastSeq;
    private ulong? _awaitingPong;
    private string? _config;
    // The config line the running helper last heard; an identical line is not sent again (a running floating
    // timer re-syncs the shell every second, and each config makes the helper restyle and rescan its dock).
    private string? _heard;

    /// <summary>Where the helper is.</summary>
    public ShellHelperPhase Phase { get; private set; } = ShellHelperPhase.Stopped;

    /// <summary>The running helper's process id from its <c>hello</c>, 0 before.</summary>
    public int HelperPid { get; private set; }

    /// <summary>The last <c>state</c> the helper sent, or null.</summary>
    public ShellHelperMessage? LastState { get; private set; }

    /// <summary>Whether the last ping was answered (true when none is out).</summary>
    public bool PingAnswered => _awaitingPong is null;

    /// <summary>Marks a start; false when one is running or the helper gave up.</summary>
    public bool Start()
    {
        if (Phase != ShellHelperPhase.Stopped)
        {
            return false;
        }
        Phase = ShellHelperPhase.Starting;
        HelperPid = 0;
        _heard = null;
        _awaitingPong = null;
        return true;
    }

    /// <summary>Takes one line from the helper; returns the message (null for a line it cannot use) and the lines
    /// to send back.</summary>
    public (ShellHelperMessage? Message, IReadOnlyList<string> Replies) OnLine(string line)
    {
        var message = ShellHelperProtocol.Parse(line);
        if (message is null || Phase is ShellHelperPhase.Stopped or ShellHelperPhase.GaveUp)
        {
            return (message, []);
        }
        switch (message.Kind)
        {
            case ShellHelperMessageKind.Hello when Phase == ShellHelperPhase.Starting:
                HelperPid = message.Pid;
                _heard = _config ?? ShellHelperProtocol.Config(journalPath);
                return (message, [_heard]);
            case ShellHelperMessageKind.Ready when Phase == ShellHelperPhase.Starting:
                Phase = ShellHelperPhase.Ready;
                break;
            case ShellHelperMessageKind.Pong when message.Seq == _awaitingPong:
                _awaitingPong = null;
                break;
            case ShellHelperMessageKind.State:
                LastState = message;
                break;
            default:
                break;
        }
        return (message, []);
    }

    /// <summary>Keeps <paramref name="configLine"/> as the <c>config</c> every handshake answers with, and returns it
    /// when the running helper should hear it now (after its <c>hello</c>, and only when it differs from the last line
    /// that helper heard), else null.</summary>
    public string? Configure(string configLine)
    {
        _config = configLine;
        if (HelperPid == 0 || Phase is not (ShellHelperPhase.Starting or ShellHelperPhase.Ready) || configLine == _heard)
        {
            return null;
        }
        _heard = configLine;
        return configLine;
    }

    /// <summary>The line to send when the helper is up (after its <c>hello</c>), else null: the helper hears
    /// state such as Game Mode only while it runs, and the next <c>config</c> carries the rest.</summary>
    public string? WhenRunning(string line) =>
        HelperPid != 0 && Phase is ShellHelperPhase.Starting or ShellHelperPhase.Ready ? line : null;

    /// <summary>A ping to send, or null when the helper is not ready or the last ping is still out.</summary>
    public string? Ping()
    {
        if (Phase != ShellHelperPhase.Ready || _awaitingPong is not null)
        {
            return null;
        }
        _awaitingPong = ++_lastSeq;
        return ShellHelperProtocol.Ping(_lastSeq);
    }

    /// <summary>The quit line, or null when nothing runs; the exit that follows is expected.</summary>
    public string? Quit()
    {
        if (Phase is not (ShellHelperPhase.Starting or ShellHelperPhase.Ready))
        {
            return null;
        }
        Phase = ShellHelperPhase.Stopping;
        return ShellHelperProtocol.Quit();
    }

    /// <summary>The helper exited at <paramref name="now"/>: nothing when it was asked to, otherwise a restart
    /// after the policy's delay, or giving up.</summary>
    public ShellHelperExit OnExited(DateTimeOffset now)
    {
        HelperPid = 0;
        _heard = null;
        _awaitingPong = null;
        switch (Phase)
        {
            case ShellHelperPhase.Stopping:
            case ShellHelperPhase.Stopped:
                Phase = ShellHelperPhase.Stopped;
                return new ShellHelperExit(ShellHelperExitAction.None, TimeSpan.Zero);
            case ShellHelperPhase.GaveUp:
                return new ShellHelperExit(ShellHelperExitAction.None, TimeSpan.Zero);
            default:
                if (_policy.NextDelay(now) is { } delay)
                {
                    Phase = ShellHelperPhase.Stopped;
                    return new ShellHelperExit(ShellHelperExitAction.Restart, delay);
                }
                Phase = ShellHelperPhase.GaveUp;
                return new ShellHelperExit(ShellHelperExitAction.GiveUp, TimeSpan.Zero);
        }
    }

    /// <summary>
    /// Reads one line of at most <see cref="ShellHelperProtocol.MaxLineBytes"/> characters from the helper's stdout;
    /// null at the end of the stream. A longer line is skipped whole and comes back as an empty string, so a broken
    /// helper can never make the host buffer without bound.
    /// </summary>
    public static string? ReadLine(TextReader reader)
    {
        ArgumentNullException.ThrowIfNull(reader);
        var line = new StringBuilder();
        var tooLong = false;
        while (true)
        {
            var c = reader.Read();
            if (c < 0)
            {
                if (tooLong)
                {
                    return "";
                }
                return line.Length > 0 ? line.ToString() : null;
            }
            if (c == '\n')
            {
                if (tooLong)
                {
                    return "";
                }
                if (line.Length > 0 && line[^1] == '\r')
                {
                    line.Length--;
                }
                return line.ToString();
            }
            if (tooLong)
            {
                continue;
            }
            if (line.Length >= ShellHelperProtocol.MaxLineBytes)
            {
                tooLong = true;
                line.Clear();
                continue;
            }
            _ = line.Append((char)c);
        }
    }
}
