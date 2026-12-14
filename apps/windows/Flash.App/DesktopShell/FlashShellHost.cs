using System.Diagnostics;
using System.Globalization;
using System.Text;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.JobObjects;

namespace Flash.App.DesktopShell;

/// <summary>
/// Runs <c>helpers\flash-shell.exe</c>: starts it with its stdio piped, puts it in a Job Object that kills it when
/// the job's last handle closes (so it never outlives Flash.exe, even when Flash.exe is killed), answers its
/// handshake, pings it, quits it cleanly and restarts it after a crash as <see cref="ShellHelperSupervisor"/>
/// decides. Lines from the helper are handed to <see cref="Message"/> on a background thread.
/// </summary>
/// <remarks>Wave 0 builds and tests this; nothing starts it yet, so the in-process dock and top bar keep the
/// taskbar until the helper takes it over.</remarks>
internal sealed partial class FlashShellHost : IDisposable
{
    private static readonly UTF8Encoding _utf8 = new(encoderShouldEmitUTF8Identifier: false);
    private readonly string _helperPath;
    private readonly ShellHelperSupervisor _supervisor;
    private readonly object _gate = new();
    private HANDLE _job;
    private Process? _process;
    private Timer? _restart;
    private bool _disposed;

    /// <summary>A host for the helper at <paramref name="helperPath"/> that hands it the journal at
    /// <paramref name="journalPath"/>.</summary>
    public FlashShellHost(string helperPath, string journalPath)
    {
        _helperPath = helperPath;
        _supervisor = new ShellHelperSupervisor(journalPath);
    }

    /// <summary>Every usable line from the helper, on a background thread.</summary>
    public event Action<ShellHelperMessage>? Message;

    /// <summary>The helper crashed too often and stays off for this run.</summary>
    public event Action? GaveUp;

    /// <summary>Where the helper is.</summary>
    public ShellHelperPhase Phase
    {
        get
        {
            lock (_gate)
            {
                return _supervisor.Phase;
            }
        }
    }

    /// <summary>Starts the helper; false when it runs already, gave up, or could not be started.</summary>
    public bool Start()
    {
        lock (_gate)
        {
            return !_disposed && _supervisor.Start() && Launch();
        }
    }

    /// <summary>Sends a ping; false when the helper is not ready or the last ping is unanswered.</summary>
    public bool Ping()
    {
        lock (_gate)
        {
            return _supervisor.Ping() is { } line && Send(line);
        }
    }

    /// <summary>Asks the helper to restore everything and exit, waits up to <paramref name="grace"/>, then ends
    /// it through its job.</summary>
    public void Stop(TimeSpan grace)
    {
        Process? process;
        lock (_gate)
        {
            _restart?.Dispose();
            _restart = null;
            if (_supervisor.Quit() is { } quit)
            {
                _ = Send(quit);
            }
            process = _process;
        }
        if (process is not null && !process.WaitForExit(grace))
        {
            AppLog.Warn("shell helper did not quit in time; ending it");
            lock (_gate)
            {
                CloseJob();
            }
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        Stop(TimeSpan.FromSeconds(2));
        lock (_gate)
        {
            _disposed = true;
            CloseJob();
            _process?.Dispose();
            _process = null;
        }
    }

    private bool Launch()
    {
        var info = new ProcessStartInfo(_helperPath)
        {
            UseShellExecute = false,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            CreateNoWindow = true,
            StandardInputEncoding = _utf8,
            StandardOutputEncoding = _utf8,
            WorkingDirectory = Path.GetDirectoryName(_helperPath) ?? "",
        };
        var process = new Process { StartInfo = info, EnableRaisingEvents = true };
        try
        {
            if (!process.Start())
            {
                process.Dispose();
                return Failed("not started");
            }
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException or IOException)
        {
            process.Dispose();
            return Failed(e.GetType().Name);
        }
        // The helper has written nothing yet: it waits for config before it touches the shell, and its stdin
        // closes with Flash.exe, so the short moment before the assignment cannot leave it behind.
        if (!AssignToJob(process))
        {
            AppLog.Warn("shell helper runs without its job; its stdin still ends it with Flash.exe");
        }
        process.Exited += (_, _) => OnExited(process);
        _process = process;
        var reader = new Thread(() => ReadLines(process)) { IsBackground = true, Name = "flash-shell-stdout" };
        reader.Start();
        AppLog.Info(string.Create(CultureInfo.InvariantCulture, $"shell helper started pid={process.Id}"));
        return true;
    }

    private bool Failed(string why)
    {
        AppLog.Warn($"shell helper not started reason={why}");
        _ = _supervisor.OnExited(DateTimeOffset.UtcNow);
        return false;
    }

    private void ReadLines(Process process)
    {
        try
        {
            var stdout = process.StandardOutput;
            while (ShellHelperSupervisor.ReadLine(stdout) is { } line)
            {
                ShellHelperMessage? message;
                lock (_gate)
                {
                    if (!ReferenceEquals(process, _process))
                    {
                        return;
                    }
                    (message, var replies) = _supervisor.OnLine(line);
                    foreach (var reply in replies)
                    {
                        _ = Send(reply);
                    }
                }
                if (message is not null)
                {
                    Message?.Invoke(message);
                }
            }
        }
        catch (Exception e) when (e is IOException or ObjectDisposedException or InvalidOperationException)
        {
            AppLog.Warn($"shell helper output ended type={e.GetType().Name}");
        }
    }

    private void OnExited(Process process)
    {
        ShellHelperExit exit;
        lock (_gate)
        {
            if (!ReferenceEquals(process, _process) || _disposed)
            {
                return;
            }
            exit = _supervisor.OnExited(DateTimeOffset.UtcNow);
            _process = null;
            if (exit.Action == ShellHelperExitAction.Restart)
            {
                _restart?.Dispose();
                _restart = new Timer(_ => RestartNow(), null, exit.Delay, Timeout.InfiniteTimeSpan);
            }
        }
        process.Dispose();
        switch (exit.Action)
        {
            case ShellHelperExitAction.Restart:
                AppLog.Warn(string.Create(CultureInfo.InvariantCulture, $"shell helper exited; restart in {exit.Delay.TotalSeconds:0} s"));
                break;
            case ShellHelperExitAction.GiveUp:
                AppLog.Warn("shell helper crashed too often; it stays off for this run");
                GaveUp?.Invoke();
                break;
            case ShellHelperExitAction.None:
            default:
                break;
        }
    }

    private void RestartNow()
    {
        lock (_gate)
        {
            _restart?.Dispose();
            _restart = null;
            if (!_disposed && _supervisor.Start())
            {
                _ = Launch();
            }
        }
    }

    private bool Send(string line)
    {
        try
        {
            if (_process is not { HasExited: false } process)
            {
                return false;
            }
            process.StandardInput.Write(line);
            process.StandardInput.Write('\n');
            process.StandardInput.Flush();
            return true;
        }
        catch (Exception e) when (e is IOException or ObjectDisposedException or InvalidOperationException)
        {
            AppLog.Warn($"shell helper input failed type={e.GetType().Name}");
            return false;
        }
    }

    // One job for the host's lifetime: closing its handle (Dispose, or the OS when Flash.exe dies) ends the helper.
    private unsafe bool AssignToJob(Process process)
    {
        if (_job.IsNull)
        {
            var job = PInvoke.CreateJobObject((Windows.Win32.Security.SECURITY_ATTRIBUTES*)null, default(PCWSTR));
            if (job.IsNull)
            {
                return false;
            }
            var limits = new JOBOBJECT_EXTENDED_LIMIT_INFORMATION();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if (!PInvoke.SetInformationJobObject(job, JOBOBJECTINFOCLASS.JobObjectExtendedLimitInformation, &limits, (uint)sizeof(JOBOBJECT_EXTENDED_LIMIT_INFORMATION)))
            {
                _ = PInvoke.CloseHandle(job);
                return false;
            }
            _job = job;
        }
        return PInvoke.AssignProcessToJobObject(_job, (HANDLE)process.Handle);
    }

    private void CloseJob()
    {
        if (!_job.IsNull)
        {
            _ = PInvoke.CloseHandle(_job);
            _job = default;
        }
    }
}
