using System.Diagnostics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Security;
using Windows.Win32.System.RemoteDesktop;
using Windows.Win32.System.StationsAndDesktops;
using Windows.Win32.System.Threading;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.UiTests;

/// <summary>Conditions under which injected input would go astray or a measurement would lie; each
/// fails the run with its cause, never skips it.</summary>
internal static unsafe class Preflight
{
    private const long MinimumFreeBytes = 2L * 1024 * 1024 * 1024;
    private const double QuietIdleShare = 0.85;
    private static readonly TimeSpan _quietWindow = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan _quietLimit = TimeSpan.FromMinutes(2);

    /// <summary>The reason the suite cannot run now, or null. <paramref name="scratch"/> is the folder the
    /// run writes to.</summary>
    public static string? Problem(string scratch)
    {
        if (SessionState() is { } session)
        {
            return session;
        }
        if (PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_REMOTESESSION) != 0)
        {
            return "this is a remote session";
        }
        if (SecureDesktop() is { } desktop)
        {
            return desktop;
        }
        if (ElevatedForeground() is { } elevated)
        {
            return elevated;
        }
        if (AnotherFlash() is { } flash)
        {
            return flash;
        }
        if (KeySender.HeldKey() is { } key)
        {
            return $"key {key} is held";
        }
        if (FreeSpace(scratch) is { } space)
        {
            return space;
        }
        return Quiet();
    }

    /// <summary>Whether this session is locked or away from the console (another user signed in, or the
    /// sign-in screen of a user switch), read from the session flags and state; null when it is neither.</summary>
    public static string? SessionState()
    {
        PWSTR buffer;
        uint bytes;
        if (!PInvoke.WTSQuerySessionInformation(HANDLE.Null, PInvoke.WTS_CURRENT_SESSION,
                WTS_INFO_CLASS.WTSSessionInfoEx, &buffer, &bytes))
        {
            // An unreadable state must not pass as unlocked.
            return "the session state is not readable";
        }
        try
        {
            var info = (WTSINFOEXW*)buffer.Value;
            if (info->Level != 1)
            {
                return "the session state is not readable";
            }
            if (info->Data.WTSInfoExLevel1.SessionState != WTS_CONNECTSTATE_CLASS.WTSActive)
            {
                return "the session is not connected to the console";
            }
            // WTS_SESSIONSTATE_LOCK is 0 on every Windows after 7.
            return info->Data.WTSInfoExLevel1.SessionFlags == 0 ? "the session is locked" : null;
        }
        finally
        {
            PInvoke.WTSFreeMemory(buffer.Value);
        }
    }

    // A UAC or sign-in prompt runs on the secure desktop: input then goes nowhere the test can see.
    private static string? SecureDesktop()
    {
        const string Problem = "a UAC or sign-in prompt is open";
        if (PInvoke.GetForegroundWindow().IsNull)
        {
            return Problem;
        }
        var desktop = PInvoke.OpenInputDesktop(0, false, DESKTOP_ACCESS_FLAGS.DESKTOP_READOBJECTS);
        if (desktop.IsNull)
        {
            return Problem;
        }
        try
        {
            var name = stackalloc char[64];
            uint needed;
            if (!PInvoke.GetUserObjectInformation((HANDLE)desktop.Value, USER_OBJECT_INFORMATION_INDEX.UOI_NAME, name, 64 * sizeof(char), &needed))
            {
                return Problem;
            }
            return new string(name).Equals("Default", StringComparison.OrdinalIgnoreCase) ? null : Problem;
        }
        finally
        {
            _ = PInvoke.CloseDesktop(desktop);
        }
    }

    // SendInput into a window of higher integrity is dropped with no error, so the run would only time out.
    private static string? ElevatedForeground()
    {
        const string Problem = "the foreground window is elevated (or its process cannot be read)";
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(PInvoke.GetForegroundWindow(), &pid);
        using var process = PInvoke.OpenProcess_SafeHandle(PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (process.IsInvalid)
        {
            return Problem;
        }
        if (!PInvoke.OpenProcessToken(process, TOKEN_ACCESS_MASK.TOKEN_QUERY, out var token))
        {
            return Problem;
        }
        using (token)
        {
            var buffer = stackalloc byte[256];
            if (!PInvoke.GetTokenInformation(token, TOKEN_INFORMATION_CLASS.TokenIntegrityLevel, buffer, 256, out _))
            {
                return Problem;
            }
            var sid = ((TOKEN_MANDATORY_LABEL*)buffer)->Label.Sid;
            var count = *PInvoke.GetSidSubAuthorityCount(sid);
            if (count == 0)
            {
                return Problem;
            }
            var rid = *PInvoke.GetSidSubAuthority(sid, (uint)(count - 1));
            return rid > PInvoke.SECURITY_MANDATORY_MEDIUM_RID ? Problem : null;
        }
    }

    // A Flash the harness did not start would take the hotkey and could take the injected keys. Only this
    // session counts: another user's Flash cannot receive this session's input.
    private static string? AnotherFlash()
    {
        uint own;
        if (!PInvoke.ProcessIdToSessionId((uint)Environment.ProcessId, &own))
        {
            return "this process's session is not readable";
        }
        foreach (var process in Process.GetProcessesByName("Flash"))
        {
            using (process)
            {
                uint session;
                // A process another user owns may not be readable: that is not this session.
                if (PInvoke.ProcessIdToSessionId((uint)process.Id, &session) && session == own)
                {
                    return $"another Flash runs in this session (process {process.Id}); quit it first";
                }
            }
        }
        return null;
    }

    private static string? FreeSpace(string scratch)
    {
        var root = Path.GetPathRoot(Path.GetFullPath(scratch));
        if (string.IsNullOrEmpty(root))
        {
            return "the scratch folder's drive is not known";
        }
        var free = new DriveInfo(root).AvailableFreeSpace;
        return free < MinimumFreeBytes ? $"under 2 GB free for the scratch folder ({free / (1024 * 1024)} MB)" : null;
    }

    // Another heavy job would distort every timing; wait for the machine to calm down, within a limit.
    private static string? Quiet()
    {
        var watch = Stopwatch.StartNew();
        var share = 0.0;
        while (watch.Elapsed < _quietLimit)
        {
            var before = SystemTimes();
            Thread.Sleep(_quietWindow);
            var after = SystemTimes();
            if (before is null || after is null)
            {
                return "the system times are not readable";
            }
            var total = (after.Value.Kernel - before.Value.Kernel) + (after.Value.User - before.Value.User);
            share = total <= 0 ? 0 : (after.Value.Idle - before.Value.Idle) / (double)total;
            if (share >= QuietIdleShare)
            {
                return null;
            }
        }
        return $"the machine is busy: {(1 - share) * 100:F0} % in use after {_quietLimit.TotalMinutes:F0} minutes";
    }

    // Kernel time includes idle time, so kernel plus user is the whole.
    private static (long Idle, long Kernel, long User)? SystemTimes()
    {
        System.Runtime.InteropServices.ComTypes.FILETIME idle, kernel, user;
        if (!PInvoke.GetSystemTimes(&idle, &kernel, &user))
        {
            return null;
        }
        return (Ticks(idle), Ticks(kernel), Ticks(user));
    }

    private static long Ticks(System.Runtime.InteropServices.ComTypes.FILETIME t) =>
        (long)(((ulong)(uint)t.dwHighDateTime << 32) | (uint)t.dwLowDateTime);
}
