using Flash.Kit.Paste;
using Windows.Win32;
using Windows.Win32.Security;
using Windows.Win32.System.Threading;

namespace Flash.App.Platform;

/// <summary>Reads the window in front for the paste: whether it is Flash, the shell or an app, and the
/// app's integrity level.</summary>
internal sealed unsafe class ForegroundProbe : IForegroundProbe
{
    // The desktop and the taskbars: Ctrl+V there would act on the shell (a files clip would copy files).
    private static readonly string[] _shellClasses = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
    private readonly uint _ownPid = (uint)Environment.ProcessId;

    public FrontKind Front()
    {
        var window = PInvoke.GetForegroundWindow();
        if (window.IsNull)
        {
            return FrontKind.None;
        }
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(window, &pid);
        if (pid == _ownPid)
        {
            return FrontKind.Flash;
        }
        var name = stackalloc char[64];
        var length = PInvoke.GetClassName(window, name, 64);
        var cls = new string(name, 0, Math.Max(0, length));
        return _shellClasses.Contains(cls, StringComparer.Ordinal) ? FrontKind.Shell : FrontKind.App;
    }

    // Input into a process of higher integrity is dropped with no error, so it is read before any key.
    public TargetIntegrity Integrity()
    {
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(PInvoke.GetForegroundWindow(), &pid);
        using var process = PInvoke.OpenProcess_SafeHandle(PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (process.IsInvalid)
        {
            return TargetIntegrity.Unreadable;
        }
        if (!PInvoke.OpenProcessToken(process, TOKEN_ACCESS_MASK.TOKEN_QUERY, out var token))
        {
            return TargetIntegrity.Unreadable;
        }
        using (token)
        {
            var buffer = stackalloc byte[256];
            if (!PInvoke.GetTokenInformation(token, TOKEN_INFORMATION_CLASS.TokenIntegrityLevel, buffer, 256, out _))
            {
                return TargetIntegrity.Unreadable;
            }
            var sid = ((TOKEN_MANDATORY_LABEL*)buffer)->Label.Sid;
            var count = *PInvoke.GetSidSubAuthorityCount(sid);
            if (count == 0)
            {
                return TargetIntegrity.Unreadable;
            }
            var rid = *PInvoke.GetSidSubAuthority(sid, (uint)(count - 1));
            return rid > PInvoke.SECURITY_MANDATORY_MEDIUM_RID ? TargetIntegrity.Elevated : TargetIntegrity.Medium;
        }
    }
}
