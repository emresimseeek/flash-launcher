using Windows.Win32;
using Windows.Win32.System.ProcessStatus;

namespace Flash.App.Platform;

/// <summary>This process's private bytes, the counter the real-app suite reads from outside.</summary>
internal static unsafe class OwnMemory
{
    /// <summary>The private bytes now, or 0 when the read failed.</summary>
    public static ulong PrivateUsage()
    {
        var counters = new PROCESS_MEMORY_COUNTERS_EX2 { cb = (uint)sizeof(PROCESS_MEMORY_COUNTERS_EX2) };
        return PInvoke.GetProcessMemoryInfo(PInvoke.GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS*)&counters, counters.cb) ? counters.PrivateUsage : 0;
    }
}
