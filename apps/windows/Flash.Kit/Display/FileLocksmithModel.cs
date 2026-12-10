using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Classification of a process holding a lock on a file or folder.</summary>
public enum FileLockHolderKind
{
    /// <summary>Interactive desktop application with a main window.</summary>
    MainWindowApp,

    /// <summary>Console or CLI application.</summary>
    ConsoleApp,

    /// <summary>Other user-space application.</summary>
    OtherApp,

    /// <summary>Windows service (protected from termination).</summary>
    Service,

    /// <summary>Critical OS process (protected from termination).</summary>
    CriticalSystem,
}

/// <summary>Actions exposed in the launcher Actions panel for File Locksmith.</summary>
public enum FileLocksmithActionKind
{
    /// <summary>Toggle the File Locksmith HUD window.</summary>
    ToggleHud,

    /// <summary>Re-scan the currently selected file or folder.</summary>
    RefreshScan,
}

/// <summary>Sizing and directory traversal safety limits for File Locksmith.</summary>
public static class FileLocksmithMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 480;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 520;

    /// <summary>Maximum directory recursion depth when scanning a folder (never follows symlinks).</summary>
    public const int MaxDirectoryDepth = 4;

    /// <summary>Maximum number of files registered with Restart Manager per folder scan.</summary>
    public const int MaxFilesPerScan = 256;
}

/// <summary>Immutable descriptor of a process currently holding a handle to the inspected path.</summary>
public sealed record FileLockHolder(
    int Pid,
    string AppName,
    string ProcessName,
    FileLockHolderKind Kind,
    bool IsRestartable,
    bool IsProtected,
    long ProcessStartTimeFileTime = 0)
{
    /// <summary>Short badge text shown on each process row in the HUD.</summary>
    public string KindBadge => IsProtected
        ? "Protected"
        : Kind switch
        {
            FileLockHolderKind.MainWindowApp => "App",
            FileLockHolderKind.ConsoleApp => "Console",
            FileLockHolderKind.Service => "Service",
            FileLockHolderKind.CriticalSystem => "Protected",
            _ => "App",
        };
}

/// <summary>Result returned by <see cref="IFileLocksmithDriver.ScanAsync"/>.</summary>
public sealed record FileLockScanResult(
    int ScannedFileCount,
    IReadOnlyList<FileLockHolder> Holders,
    bool Truncated = false,
    string? ErrorMessage = null);

/// <summary>Native Windows Restart Manager and process action driver.</summary>
public interface IFileLocksmithDriver
{
    /// <summary>Inspects who is locking <paramref name="targetPath"/> (file or bounded folder scan).</summary>
    Task<FileLockScanResult> ScanAsync(string targetPath, CancellationToken ct = default);

    /// <summary>Sends a graceful close request (<c>CloseMainWindow</c>) to an unprotected user process.</summary>
    bool CloseAppGracefully(int pid, long expectedStartTimeFileTime = 0);

    /// <summary>Force-terminates a single unprotected user process (<c>Kill(entireProcessTree: false)</c>).</summary>
    bool ForceEndProcess(int pid, long expectedStartTimeFileTime = 0);

    /// <summary>Reveals <paramref name="targetPath"/> in File Explorer.</summary>
    bool RevealInExplorer(string targetPath);
}

/// <summary>Host callback for rendering updates to the File Locksmith HUD window.</summary>
public interface IFileLocksmithHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for File Locksmith.</summary>
public static class FileLocksmithAction
{
    /// <summary>Icon key for toggling the File Locksmith HUD.</summary>
    public const string ToggleIcon = "file-locksmith-toggle";

    /// <summary>Icon key for refreshing the active File Locksmith scan.</summary>
    public const string RefreshIcon = "file-locksmith-refresh";

    /// <summary>Global shortcut to toggle the File Locksmith HUD (Ctrl+Alt+I, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('I', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for File Locksmith.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "File Locksmith (Who Is Locking This File?)",
            Footer: "File Locksmith",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "File Locksmith: Refresh Lock Scan",
            Footer: "Refresh Locks",
            NamesFrontApp: false,
            Icon: RefreshIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="FileLocksmithActionKind"/>.</summary>
    public static FileLocksmithActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => FileLocksmithActionKind.ToggleHud,
        RefreshIcon => FileLocksmithActionKind.RefreshScan,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for File Locksmith ("Who is locking this file?").
/// Enforces the protected-process shield, two-step Force End confirmation, path validation,
/// and strictly privacy-safe count-only logging (zero file paths or process names).
/// </summary>
public sealed class FileLocksmithModel
{
    private static readonly HashSet<string> _protectedSystemNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "system",
        "idle",
        "registry",
        "smss",
        "csrss",
        "wininit",
        "winlogon",
        "services",
        "lsass",
        "svchost",
        "dwm",
        "fontdrvhost",
        "memory compression",
    };

    private readonly int _currentPid;
    private readonly Func<long> _clockMs;
    private readonly int _forceConfirmGuardMs;
    private List<FileLockHolder> _holders = [];
    private long _scanGeneration;
    private long _pendingForceEndArmedAtMs;

    /// <summary>Creates a new model with optional overrides for deterministic unit tests.</summary>
    public FileLocksmithModel(
        int? currentPidOverride = null,
        Func<long>? clockMs = null,
        int forceConfirmGuardMs = 0)
    {
        _currentPid = currentPidOverride ?? Environment.ProcessId;
        _clockMs = clockMs ?? (() => Environment.TickCount64);
        _forceConfirmGuardMs = Math.Max(0, forceConfirmGuardMs);
    }

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether a Restart Manager scan is currently running.</summary>
    public bool IsScanning { get; private set; }

    /// <summary>Currently inspected file or folder path.</summary>
    public string? TargetPath { get; private set; }

    /// <summary>Number of files inspected in the most recent scan.</summary>
    public int ScannedFileCount { get; private set; }

    /// <summary>Whether a folder scan hit the safety limit of <see cref="FileLocksmithMetrics.MaxFilesPerScan"/>.</summary>
    public bool WasTruncated { get; private set; }

    /// <summary>Processes currently holding locks on <see cref="TargetPath"/>.</summary>
    public IReadOnlyList<FileLockHolder> Holders => _holders;

    /// <summary>Number of protected processes in <see cref="Holders"/>.</summary>
    public int ProtectedCount => _holders.Count(h => h.IsProtected);

    /// <summary>PID awaiting explicit second-click confirmation for Force End, if any.</summary>
    public int? PendingForceEndPid { get; private set; }

    /// <summary>Non-PII status banner message for HUD display.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Determines whether a process must be shielded from close/kill actions.</summary>
    public static bool IsProtectedProcess(
        int pid,
        string? processName,
        FileLockHolderKind kind,
        int? currentPidOverride = null)
    {
        var selfPid = currentPidOverride ?? Environment.ProcessId;
        if (pid <= 4 || pid == selfPid)
        {
            return true;
        }
        if (kind is FileLockHolderKind.CriticalSystem or FileLockHolderKind.Service)
        {
            return true;
        }
        if (string.IsNullOrWhiteSpace(processName))
        {
            return false;
        }
        var stem = processName.Trim();
        if (stem.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            stem = stem[..^4];
        }
        return _protectedSystemNames.Contains(stem);
    }

    /// <summary>Validates that <paramref name="path"/> is non-empty and has no <c>..</c> traversal segments.</summary>
    public static bool ValidateTargetPath(string? path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return false;
        }
        var trimmed = path.Trim().Trim('"');
        if (string.IsNullOrWhiteSpace(trimmed))
        {
            return false;
        }
        var segments = trimmed.Split(['\\', '/'], StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < segments.Length; i++)
        {
            if (string.Equals(segments[i], "..", StringComparison.Ordinal))
            {
                return false;
            }
        }
        return true;
    }

    /// <summary>Marks the HUD visible.</summary>
    public void Show(IFileLocksmithHost? host = null)
    {
        IsVisible = true;
        LastAction = "show";
        host?.RenderHud();
    }

    /// <summary>Marks the HUD hidden, invalidates in-flight scans, and clears stale lock holders.</summary>
    public void Hide(IFileLocksmithHost? host = null)
    {
        Interlocked.Increment(ref _scanGeneration);
        IsVisible = false;
        IsScanning = false;
        PendingForceEndPid = null;
        _pendingForceEndArmedAtMs = 0;
        _holders = [];
        ScannedFileCount = 0;
        WasTruncated = false;
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Scans <paramref name="path"/> via <paramref name="driver"/> and enforces the protected-process shield.</summary>
    public async Task<bool> ScanPathAsync(
        string? path,
        IFileLocksmithDriver driver,
        IFileLocksmithHost? host = null,
        CancellationToken ct = default)
    {
        if (!ValidateTargetPath(path))
        {
            StatusMessage = "Select or drop a valid file or folder";
            LastAction = "invalid_path";
            host?.RenderHud();
            return false;
        }

        var generation = Interlocked.Increment(ref _scanGeneration);
        var normalizedPath = path!.Trim().Trim('"');
        TargetPath = normalizedPath;
        PendingForceEndPid = null;
        _pendingForceEndArmedAtMs = 0;
        IsScanning = true;
        StatusMessage = null;
        LastAction = "scan";
        host?.RenderHud();

        try
        {
            var result = await driver.ScanAsync(normalizedPath, ct).ConfigureAwait(false);
            if (Volatile.Read(ref _scanGeneration) != generation)
            {
                return false;
            }
            ScannedFileCount = Math.Max(0, result.ScannedFileCount);
            WasTruncated = result.Truncated;
            _holders = result.Holders
                .Select(h => h with
                {
                    IsProtected = h.IsProtected || IsProtectedProcess(h.Pid, h.ProcessName, h.Kind, _currentPid),
                })
                .OrderBy(h => h.IsProtected)
                .ThenBy(h => h.AppName, StringComparer.OrdinalIgnoreCase)
                .ThenBy(h => h.Pid)
                .ToList();
            StatusMessage = !string.IsNullOrWhiteSpace(result.ErrorMessage)
                ? result.ErrorMessage
                : (_holders.Count == 0 ? "No processes are locking this path" : null);
            LastAction = !string.IsNullOrWhiteSpace(result.ErrorMessage) ? "scan_error" : "scanned";
            return string.IsNullOrWhiteSpace(result.ErrorMessage);
        }
        catch (OperationCanceledException)
        {
            if (Volatile.Read(ref _scanGeneration) == generation)
            {
                LastAction = "cancelled";
            }
            return false;
        }
        catch
        {
            if (Volatile.Read(ref _scanGeneration) == generation)
            {
                _holders = [];
                ScannedFileCount = 0;
                StatusMessage = "Unable to inspect file locks";
                LastAction = "scan_error";
            }
            return false;
        }
        finally
        {
            if (Volatile.Read(ref _scanGeneration) == generation)
            {
                IsScanning = false;
                host?.RenderHud();
            }
        }
    }

    /// <summary>Attempts graceful close (<c>CloseMainWindow</c>) on an unprotected process.</summary>
    public bool RequestCloseApp(int pid, IFileLocksmithDriver driver, IFileLocksmithHost? host = null)
    {
        var holder = _holders.FirstOrDefault(h => h.Pid == pid);
        if (holder is null || holder.IsProtected)
        {
            StatusMessage = "Protected system processes cannot be closed";
            LastAction = "blocked_protected";
            host?.RenderHud();
            return false;
        }

        PendingForceEndPid = null;
        _pendingForceEndArmedAtMs = 0;
        var ok = driver.CloseAppGracefully(pid, holder.ProcessStartTimeFileTime);
        LastAction = ok ? "close_app" : "close_failed";
        StatusMessage = ok ? "Sent graceful close request" : "Could not close application (process may have exited or changed)";
        host?.RenderHud();
        return ok;
    }

    /// <summary>
    /// Two-step Force End flow: first call arms confirmation (<see cref="PendingForceEndPid"/>) and returns false;
    /// second call for the same unprotected PID after any configured double-click guard executes <c>ForceEndProcess</c>.
    /// </summary>
    public bool RequestForceEnd(int pid, IFileLocksmithDriver driver, IFileLocksmithHost? host = null)
    {
        var holder = _holders.FirstOrDefault(h => h.Pid == pid);
        if (holder is null || holder.IsProtected)
        {
            PendingForceEndPid = null;
            _pendingForceEndArmedAtMs = 0;
            StatusMessage = "Protected system processes cannot be ended";
            LastAction = "blocked_protected";
            host?.RenderHud();
            return false;
        }

        var nowMs = _clockMs();
        if (PendingForceEndPid != pid)
        {
            PendingForceEndPid = pid;
            _pendingForceEndArmedAtMs = nowMs;
            LastAction = "confirm_force";
            StatusMessage = "Click Confirm End again to terminate this process";
            host?.RenderHud();
            return false;
        }

        if (_forceConfirmGuardMs > 0 && nowMs - _pendingForceEndArmedAtMs < _forceConfirmGuardMs)
        {
            LastAction = "confirm_guard";
            StatusMessage = "Wait a moment, then click Confirm End to terminate";
            host?.RenderHud();
            return false;
        }

        PendingForceEndPid = null;
        _pendingForceEndArmedAtMs = 0;
        var ok = driver.ForceEndProcess(pid, holder.ProcessStartTimeFileTime);
        LastAction = ok ? "force_end" : "force_end_failed";
        StatusMessage = ok ? "Process ended" : "Could not end process (process may have exited or changed)";
        host?.RenderHud();
        return ok;
    }

    /// <summary>Cancels any pending Force End confirmation.</summary>
    public void CancelForceEndConfirmation(IFileLocksmithHost? host = null)
    {
        if (PendingForceEndPid is not null)
        {
            PendingForceEndPid = null;
            _pendingForceEndArmedAtMs = 0;
            StatusMessage = null;
            host?.RenderHud();
        }
    }

    /// <summary>Resets state cleanly on shutdown.</summary>
    public void Shutdown()
    {
        Interlocked.Increment(ref _scanGeneration);
        IsVisible = false;
        IsScanning = false;
        PendingForceEndPid = null;
        _pendingForceEndArmedAtMs = 0;
        _holders = [];
        ScannedFileCount = 0;
        WasTruncated = false;
        LastAction = "shutdown";
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts only; zero paths or process names).</summary>
    public string FormatSummary()
    {
        if (IsScanning)
        {
            return "File Locksmith: Scanning...";
        }
        if (string.IsNullOrWhiteSpace(TargetPath))
        {
            return "File Locksmith: Ready";
        }
        return _holders.Count == 0
            ? "File Locksmith: No locks found"
            : string.Format(
                CultureInfo.InvariantCulture,
                "File Locksmith: {0} {1} locking",
                _holders.Count,
                _holders.Count == 1 ? "process" : "processes");
    }

    /// <summary>Formats a strictly privacy-safe log line (counts and action only; never file paths or process names).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "file_locksmith shown={0} scanned={1} holders={2} protected={3} action={4}",
        IsVisible,
        ScannedFileCount,
        _holders.Count,
        ProtectedCount,
        LastAction);
}
