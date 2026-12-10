using Windows.Win32;

namespace Flash.Kit.Support;

/// <summary>The calling thread's own CPU time, so a worker's cost is not mixed with the rest of the process.</summary>
public static unsafe class ThreadCpu
{
    /// <summary>User plus kernel time of the calling thread, in 100 ns units; 0 when it cannot be read.</summary>
    public static long Now()
    {
        System.Runtime.InteropServices.ComTypes.FILETIME created, exited, kernel, user;
        if (!PInvoke.GetThreadTimes(PInvoke.GetCurrentThread(), &created, &exited, &kernel, &user))
        {
            return 0;
        }
        return Ticks(kernel) + Ticks(user);
    }

    private static long Ticks(System.Runtime.InteropServices.ComTypes.FILETIME t) => ((long)(uint)t.dwHighDateTime << 32) | (uint)t.dwLowDateTime;
}
