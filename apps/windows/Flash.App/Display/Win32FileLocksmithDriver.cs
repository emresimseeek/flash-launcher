using System.Diagnostics;
using System.Runtime.InteropServices;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.RestartManager;

namespace Flash.App.Display;

/// <summary>
/// Pure CsWin32 (<c>PInvoke.Rm*</c>) Windows Restart Manager driver for File Locksmith.
/// Requires zero administrator privileges, zero hand-written <c>[LibraryImport]</c>/<c>[DllImport]</c>,
/// never follows reparse points/symlinks, bounds folder scans to depth 4 and 256 files, and
/// guarantees <c>RmEndSession</c> in <c>finally</c>.
/// </summary>
internal sealed partial class Win32FileLocksmithDriver : IFileLocksmithDriver
{
    /// <inheritdoc />
    public Task<FileLockScanResult> ScanAsync(string targetPath, CancellationToken ct = default) =>
        Task.Run(() => ScanInternal(targetPath, ct), ct);

    /// <inheritdoc />
    public bool CloseAppGracefully(int pid, long expectedStartTimeFileTime = 0)
    {
        if (FileLocksmithModel.IsProtectedProcess(pid, null, FileLockHolderKind.OtherApp))
        {
            return false;
        }
        try
        {
            using var proc = Process.GetProcessById(pid);
            if (!MatchesExpectedStartTime(proc, expectedStartTimeFileTime))
            {
                return false;
            }
            if (FileLocksmithModel.IsProtectedProcess(pid, proc.ProcessName, FileLockHolderKind.OtherApp))
            {
                return false;
            }
            return proc.CloseMainWindow();
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool ForceEndProcess(int pid, long expectedStartTimeFileTime = 0)
    {
        if (FileLocksmithModel.IsProtectedProcess(pid, null, FileLockHolderKind.OtherApp))
        {
            return false;
        }
        try
        {
            using var proc = Process.GetProcessById(pid);
            if (!MatchesExpectedStartTime(proc, expectedStartTimeFileTime))
            {
                return false;
            }
            if (FileLocksmithModel.IsProtectedProcess(pid, proc.ProcessName, FileLockHolderKind.OtherApp))
            {
                return false;
            }
            proc.Kill(entireProcessTree: false);
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public bool RevealInExplorer(string targetPath)
    {
        if (string.IsNullOrWhiteSpace(targetPath))
        {
            return false;
        }
        try
        {
            var psi = new ProcessStartInfo("explorer.exe")
            {
                UseShellExecute = false,
            };
            if (File.Exists(targetPath))
            {
                psi.ArgumentList.Add("/select," + targetPath);
            }
            else if (Directory.Exists(targetPath))
            {
                psi.ArgumentList.Add(targetPath);
            }
            else
            {
                return false;
            }
            _ = Process.Start(psi);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static FileLockScanResult ScanInternal(string targetPath, CancellationToken ct)
    {
        var (files, truncated) = CollectTargetFiles(targetPath, ct);
        if (files.Count == 0)
        {
            return new FileLockScanResult(
                ScannedFileCount: 0,
                Holders: [],
                Truncated: false,
                ErrorMessage: "File or folder not found");
        }

        ct.ThrowIfCancellationRequested();
        var (holders, errorMessage) = QueryRestartManager(files, ct);
        return new FileLockScanResult(
            ScannedFileCount: files.Count,
            Holders: holders,
            Truncated: truncated,
            ErrorMessage: errorMessage);
    }

    private static (List<string> Files, bool Truncated) CollectTargetFiles(string targetPath, CancellationToken ct)
    {
        var files = new List<string>();
        if (File.Exists(targetPath))
        {
            files.Add(targetPath);
            return (files, false);
        }

        if (!Directory.Exists(targetPath))
        {
            return (files, false);
        }

        var truncated = false;
        var queue = new Queue<(string Dir, int Depth)>();
        queue.Enqueue((targetPath, 0));

        while (queue.Count > 0 && files.Count < FileLocksmithMetrics.MaxFilesPerScan)
        {
            ct.ThrowIfCancellationRequested();
            var (dir, depth) = queue.Dequeue();

            try
            {
                if ((File.GetAttributes(dir) & FileAttributes.ReparsePoint) != 0)
                {
                    continue;
                }
            }
            catch
            {
                continue;
            }

            try
            {
                foreach (var file in Directory.EnumerateFiles(dir))
                {
                    ct.ThrowIfCancellationRequested();
                    if (files.Count >= FileLocksmithMetrics.MaxFilesPerScan)
                    {
                        truncated = true;
                        break;
                    }
                    try
                    {
                        if ((File.GetAttributes(file) & FileAttributes.ReparsePoint) != 0)
                        {
                            continue;
                        }
                        files.Add(file);
                    }
                    catch
                    {
                        // Skip inaccessible entries.
                    }
                }
            }
            catch
            {
                // Skip unreadable directories.
            }

            if (depth >= FileLocksmithMetrics.MaxDirectoryDepth || files.Count >= FileLocksmithMetrics.MaxFilesPerScan)
            {
                continue;
            }

            try
            {
                foreach (var sub in Directory.EnumerateDirectories(dir))
                {
                    ct.ThrowIfCancellationRequested();
                    queue.Enqueue((sub, depth + 1));
                }
            }
            catch
            {
                // Skip unreadable subdirectories.
            }
        }

        return (files, truncated);
    }

    private static unsafe (IReadOnlyList<FileLockHolder> Holders, string? ErrorMessage) QueryRestartManager(
        List<string> files,
        CancellationToken ct)
    {
        uint sessionHandle = 0;
        var sessionKey = new char[256];
        WIN32_ERROR startResult;
        fixed (char* keyPtr = sessionKey)
        {
            startResult = PInvoke.RmStartSession(&sessionHandle, 0, new PWSTR(keyPtr));
        }

        if (startResult != WIN32_ERROR.ERROR_SUCCESS)
        {
            return ([], "Could not start Windows Restart Manager session");
        }

        try
        {
            ct.ThrowIfCancellationRequested();
            if (!RegisterFiles(sessionHandle, files))
            {
                return ([], "Could not register path with Windows Restart Manager");
            }

            ct.ThrowIfCancellationRequested();
            return ReadAffectedProcesses(sessionHandle);
        }
        finally
        {
            _ = PInvoke.RmEndSession(sessionHandle);
        }
    }

    private static unsafe bool RegisterFiles(uint sessionHandle, List<string> files)
    {
        var pinned = new nint[files.Count];
        try
        {
            for (var i = 0; i < files.Count; i++)
            {
                pinned[i] = Marshal.StringToHGlobalUni(files[i]);
            }

            var pwstrs = new PCWSTR[files.Count];
            for (var i = 0; i < files.Count; i++)
            {
                pwstrs[i] = new PCWSTR((char*)pinned[i]);
            }

            fixed (PCWSTR* pFiles = pwstrs)
            {
                var res = PInvoke.RmRegisterResources(
                    sessionHandle,
                    (uint)files.Count,
                    pFiles,
                    0,
                    null,
                    0,
                    null);
                return res == WIN32_ERROR.ERROR_SUCCESS;
            }
        }
        finally
        {
            for (var i = 0; i < pinned.Length; i++)
            {
                if (pinned[i] != nint.Zero)
                {
                    Marshal.FreeHGlobal(pinned[i]);
                }
            }
        }
    }

    private static unsafe (IReadOnlyList<FileLockHolder> Holders, string? ErrorMessage) ReadAffectedProcesses(uint sessionHandle)
    {
        uint needed = 0;
        uint count = 0;
        uint rebootReasons = 0;

        var res = PInvoke.RmGetList(sessionHandle, out needed, ref count, Span<RM_PROCESS_INFO>.Empty, out rebootReasons);
        if (res == WIN32_ERROR.ERROR_SUCCESS && needed == 0)
        {
            return ([], null);
        }
        if (res != WIN32_ERROR.ERROR_MORE_DATA && res != WIN32_ERROR.ERROR_SUCCESS)
        {
            return ([], "Windows Restart Manager query failed");
        }

        for (var attempt = 0; attempt < 3; attempt++)
        {
            var capacity = Math.Max(needed, 1u);
            var buffer = new RM_PROCESS_INFO[capacity];
            count = capacity;

            res = PInvoke.RmGetList(sessionHandle, out needed, ref count, buffer.AsSpan(), out rebootReasons);

            if (res == WIN32_ERROR.ERROR_MORE_DATA)
            {
                continue;
            }
            if (res != WIN32_ERROR.ERROR_SUCCESS)
            {
                return ([], "Windows Restart Manager query failed");
            }

            var seenPids = new HashSet<int>();
            var holders = new List<FileLockHolder>((int)count);
            for (var i = 0; i < count; i++)
            {
                var info = buffer[i];
                var pid = (int)info.Process.dwProcessId;
                if (pid <= 0 || !seenPids.Add(pid))
                {
                    continue;
                }

                var startTimeFileTime = ((long)(uint)info.Process.ProcessStartTime.dwHighDateTime << 32)
                    | (uint)info.Process.ProcessStartTime.dwLowDateTime;
                var appName = info.strAppName.ToString().Trim();
                var procName = TryReadProcessName(pid, appName);
                if (string.IsNullOrWhiteSpace(appName))
                {
                    appName = procName;
                }

                var kind = MapAppType(info.ApplicationType);
                var isProtected = FileLocksmithModel.IsProtectedProcess(pid, procName, kind);
                holders.Add(new FileLockHolder(
                    Pid: pid,
                    AppName: appName,
                    ProcessName: procName,
                    Kind: kind,
                    IsRestartable: info.bRestartable,
                    IsProtected: isProtected,
                    ProcessStartTimeFileTime: startTimeFileTime));
            }
            return (holders, null);
        }

        return ([], "Windows Restart Manager query did not converge");
    }

    private static bool MatchesExpectedStartTime(Process proc, long expectedStartTimeFileTime)
    {
        if (expectedStartTimeFileTime <= 0)
        {
            return true;
        }
        try
        {
            var actual = proc.StartTime.ToFileTimeUtc();
            return Math.Abs(actual - expectedStartTimeFileTime) <= TimeSpan.FromSeconds(2).Ticks;
        }
        catch
        {
            return false;
        }
    }

    private static FileLockHolderKind MapAppType(RM_APP_TYPE appType) => appType switch
    {
        RM_APP_TYPE.RmMainWindow => FileLockHolderKind.MainWindowApp,
        RM_APP_TYPE.RmConsole => FileLockHolderKind.ConsoleApp,
        RM_APP_TYPE.RmService => FileLockHolderKind.Service,
        RM_APP_TYPE.RmCritical => FileLockHolderKind.CriticalSystem,
        _ => FileLockHolderKind.OtherApp,
    };

    private static string TryReadProcessName(int pid, string fallback)
    {
        try
        {
            using var proc = Process.GetProcessById(pid);
            return proc.ProcessName;
        }
        catch
        {
            return string.IsNullOrWhiteSpace(fallback) ? "Process" : fallback;
        }
    }
}
