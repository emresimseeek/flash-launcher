using System.Runtime.InteropServices.ComTypes;
using Windows.Win32;
using Windows.Win32.System.ProcessStatus;
using Windows.Win32.System.Threading;

namespace Flash.UiTests;

/// <summary>CPU and memory of the app under test, read from outside.</summary>
internal static unsafe class ProcessMetrics
{
    /// <summary>One reading.</summary>
    public readonly record struct Sample(long CpuTicks100ns, ulong Cycles, ulong PrivateUsage, ulong PrivateWorkingSet, ulong NonPagedPool);

    /// <summary>Reads user + kernel time, the cycle count and the private memory of <paramref name="pid"/>.</summary>
    public static Sample Read(uint pid)
    {
        var handle = PInvoke.OpenProcess(PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (handle.IsNull)
        {
            throw new InvalidOperationException($"process {pid} not opened");
        }
        try
        {
            FILETIME created, exited, kernel, user;
            if (!PInvoke.GetProcessTimes(handle, &created, &exited, &kernel, &user))
            {
                throw new InvalidOperationException("GetProcessTimes failed");
            }
            // A failed read would return zeros, which every budget accepts.
            ulong cycles;
            if (!PInvoke.QueryProcessCycleTime(handle, &cycles))
            {
                throw new InvalidOperationException("QueryProcessCycleTime failed");
            }
            var counters = new PROCESS_MEMORY_COUNTERS_EX2 { cb = (uint)sizeof(PROCESS_MEMORY_COUNTERS_EX2) };
            if (!PInvoke.GetProcessMemoryInfo(handle, (PROCESS_MEMORY_COUNTERS*)&counters, counters.cb))
            {
                throw new InvalidOperationException("GetProcessMemoryInfo failed");
            }
            return new Sample(Ticks(kernel) + Ticks(user), cycles, counters.PrivateUsage, counters.PrivateWorkingSetSize, counters.QuotaNonPagedPoolUsage);
        }
        finally
        {
            _ = PInvoke.CloseHandle(handle);
        }
    }

    private static long Ticks(FILETIME t) => (long)(((ulong)(uint)t.dwHighDateTime << 32) | (uint)t.dwLowDateTime);
}
