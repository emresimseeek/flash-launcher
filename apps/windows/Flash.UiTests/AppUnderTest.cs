using System.Diagnostics;
using Microsoft.Win32.SafeHandles;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.System.Threading;
using Windows.Win32.UI.Shell;

namespace Flash.UiTests;

/// <summary>
/// The registered Flash package, started by its app id with the test switches in the activation
/// arguments. Only the process this object started is ever ended.
/// </summary>
internal sealed class AppUnderTest : IDisposable
{
    // Opened right after the start, so a later wait or end can only reach this process, never another
    // that reused its id after it exited.
    private readonly SafeFileHandle _process;
    private bool _disposed;

    // A relaunch on a folder appends to the same timing file: this instance reads only its own lines.
    private readonly int _firstLine;

    private AppUnderTest(string aumid, string scratch, uint pid, int firstLine)
    {
        _firstLine = firstLine;
        Aumid = aumid;
        Scratch = scratch;
        Pid = pid;
        _process = PInvoke.OpenProcess_SafeHandle(
            PROCESS_ACCESS_RIGHTS.PROCESS_SYNCHRONIZE | PROCESS_ACCESS_RIGHTS.PROCESS_TERMINATE | PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION,
            false, pid);
        if (_process.IsInvalid)
        {
            throw new InvalidOperationException($"Flash (process {pid}) could not be opened");
        }
    }

    /// <summary>The app id (package family name and "!Flash").</summary>
    public string Aumid { get; }

    /// <summary>This run's scratch folder: data, cache and the timing file.</summary>
    public string Scratch { get; }

    /// <summary>The process ActivateApplication returned.</summary>
    public uint Pid { get; }

    /// <summary>Whether the process this object started is still running.</summary>
    public bool Running => PInvoke.WaitForSingleObject(_process, 0) == WAIT_EVENT.WAIT_TIMEOUT;

    /// <summary>Whether teardown had to end the process because it did not quit within 5 s.</summary>
    public bool Terminated { get; private set; }

    /// <summary>The panel's window, once it has been seen in front; null before.</summary>
    public HWND PanelWindow { get; private set; }

    /// <summary>Whether Flash's panel is the foreground window now (and remembers that window).</summary>
    public unsafe bool PanelInFront()
    {
        var window = PInvoke.GetForegroundWindow();
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(window, &pid);
        if (pid != Pid || window == OwnerWindow())
        {
            return false;
        }
        PanelWindow = window;
        return true;
    }

    /// <summary>Whether the panel's window is cloaked, as DWM reports it; false while it is not known.</summary>
    public unsafe bool PanelCloaked()
    {
        if (PanelWindow.IsNull)
        {
            return false;
        }
        uint cloaked;
        return PInvoke.DwmGetWindowAttribute(PanelWindow, DWMWINDOWATTRIBUTE.DWMWA_CLOAKED, &cloaked, sizeof(uint)).Succeeded && cloaked != 0;
    }

    /// <summary>The timing file the app writes.</summary>
    public string TimingFile => Path.Combine(Scratch, "timing.log");

    /// <summary>The activation arguments: every path quoted; a path with a quote is refused. The data
    /// folder is the scratch folder's own unless a step names another one.</summary>
    public static string Arguments(string scratch, string? data = null)
    {
        data ??= Path.Combine(scratch, "data");
        if (scratch.Contains('"', StringComparison.Ordinal) || data.Contains('"', StringComparison.Ordinal))
        {
            throw new ArgumentException("a scratch path may not contain a quote", nameof(scratch));
        }
        // Every launch carries the three safety switches: no system command runs for real, the
        // owner's app-local store is never written and the startup state is never changed.
        return $"--data-dir \"{data}\" --cache-dir \"{Path.Combine(scratch, "cache")}\" --timing-file \"{Path.Combine(scratch, "timing.log")}\" {SafetySwitches}";
    }

    /// <summary>The switches every test launch passes, and its ready line must report back.</summary>
    public const string SafetySwitches = "--system-runner record --settings-store memory --no-login-item";

    /// <summary>Fails unless the ready line reports every safety switch as passed, and every file root
    /// the launch indexes inside its own scratch folder.</summary>
    public static void AssertSafe(string ready)
    {
        foreach (var (key, value) in new[] { ("runner", "record"), ("settings_store", "memory"), ("login_item", "fake"), ("files_scratch", "1") })
        {
            if (Field(ready, key) != value)
            {
                throw new InvalidOperationException($"the launch did not pass {key}={value} (ready line: {key}={Field(ready, key)})");
            }
        }
    }

    /// <summary>Starts the package and returns its process id.</summary>
    public static uint Activate(string aumid, string arguments)
    {
        var manager = ApplicationActivationManager.CreateInstance<IApplicationActivationManager>();
        manager.ActivateApplication(aumid, arguments, ACTIVATEOPTIONS.AO_NONE, out var pid);
        return pid;
    }

    /// <summary>Waits for a process this test started to end; true when it is gone (or already was).</summary>
    public static bool WaitForExit(uint pid, TimeSpan limit)
    {
        using var handle = PInvoke.OpenProcess_SafeHandle(PROCESS_ACCESS_RIGHTS.PROCESS_SYNCHRONIZE, false, pid);
        return handle.IsInvalid || PInvoke.WaitForSingleObject(handle, (uint)limit.TotalMilliseconds) == WAIT_EVENT.WAIT_OBJECT_0;
    }

    /// <summary>The number of processes named Flash in this session; another user's do not count.</summary>
    public static unsafe int FlashProcessesInThisSession()
    {
        uint own;
        _ = PInvoke.ProcessIdToSessionId((uint)Environment.ProcessId, &own);
        var count = 0;
        foreach (var process in System.Diagnostics.Process.GetProcessesByName("Flash"))
        {
            using (process)
            {
                uint session;
                if (PInvoke.ProcessIdToSessionId((uint)process.Id, &session) && session == own && !process.HasExited)
                {
                    count++;
                }
            }
        }
        return count;
    }

    /// <summary>Starts Flash on a fresh scratch folder.</summary>
    public static AppUnderTest Start(string aumid, string scratch) => Start(aumid, scratch, Arguments(scratch));

    /// <summary>Starts Flash on a fresh scratch folder with arguments a probe chose.</summary>
    public static AppUnderTest Start(string aumid, string scratch, string arguments)
    {
        Directory.CreateDirectory(scratch);
        // Every launch indexes a fixture of its own scratch folder only, and never talks to a fast
        // indexing service; a step that needs other roots writes them into the config first.
        var data = DataDir(arguments) ?? Path.Combine(scratch, "data");
        if (!FileFixture.HasRoots(data))
        {
            FileFixture.WriteRoots(data, FileFixture.Small(scratch));
        }
        if (!arguments.Contains("--index-helper", StringComparison.Ordinal))
        {
            arguments += " --index-helper off";
        }
        var earlier = ReadLines(Path.Combine(scratch, "timing.log")).Count;
        return new AppUnderTest(aumid, scratch, Activate(aumid, arguments), earlier);
    }

    // The data folder a launch's arguments name (always quoted by the harness).
    private static string? DataDir(string arguments)
    {
        const string Switch = "--data-dir \"";
        var at = arguments.IndexOf(Switch, StringComparison.Ordinal);
        if (at < 0)
        {
            return null;
        }
        var start = at + Switch.Length;
        var end = arguments.IndexOf('"', start);
        return end < 0 ? null : arguments[start..end];
    }

    /// <summary>This instance's timing lines so far (the app keeps the file open for appending).</summary>
    public IReadOnlyList<string> Lines() => [.. ReadLines(TimingFile).Skip(_firstLine)];

    private static IReadOnlyList<string> ReadLines(string path)
    {
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(stream);
            return reader.ReadToEnd().Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        }
        catch (FileNotFoundException)
        {
            return [];
        }
        catch (DirectoryNotFoundException)
        {
            return [];
        }
    }

    /// <summary>Polls every 10 ms until a line starting with <paramref name="prefix"/> appears after the
    /// first <paramref name="skip"/> lines, or null after <paramref name="limit"/>.</summary>
    public string? WaitForLine(string prefix, TimeSpan limit, int skip = 0)
    {
        var watch = Stopwatch.StartNew();
        while (watch.Elapsed < limit)
        {
            var lines = Lines();
            for (var i = skip; i < lines.Count; i++)
            {
                if (lines[i].StartsWith(prefix, StringComparison.Ordinal))
                {
                    return lines[i];
                }
            }
            Thread.Sleep(10);
        }
        return null;
    }

    /// <summary>The value of <paramref name="key"/> in a timing line ("key=value").</summary>
    public static string? Field(string line, string key)
    {
        foreach (var part in line.Split(' '))
        {
            if (part.StartsWith(key + "=", StringComparison.Ordinal))
            {
                return part[(key.Length + 1)..];
            }
        }
        return null;
    }

    /// <summary>Flash's hidden owner window in this process, or null.</summary>
    public unsafe HWND OwnerWindow()
    {
        var after = HWND.Null;
        while (true)
        {
            fixed (char* cls = "Flash.Owner")
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, cls, (PCWSTR)null);
            }
            if (after.IsNull)
            {
                return HWND.Null;
            }
            uint pid;
            _ = PInvoke.GetWindowThreadProcessId(after, &pid);
            if (pid == Pid)
            {
                return after;
            }
        }
    }

    /// <summary>Asks Flash to quit the way "Quit Flash" does, waits, then ends this process only.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        using (_process)
        {
            var owner = OwnerWindow();
            if (!owner.IsNull)
            {
                _ = PInvoke.PostMessage(owner, PInvoke.WM_CLOSE, default, default);
            }
            if (PInvoke.WaitForSingleObject(_process, 5000) != WAIT_EVENT.WAIT_OBJECT_0)
            {
                Terminated = true;
                _ = PInvoke.TerminateProcess(_process, 1);
                // Termination is asynchronous: the clipboard guard restores only once this process is gone.
                _ = PInvoke.WaitForSingleObject(_process, 5000);
            }
        }
    }
}
