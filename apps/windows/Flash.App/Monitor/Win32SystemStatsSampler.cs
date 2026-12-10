using System.Runtime.InteropServices;
using Flash.Kit.SystemMonitor;

namespace Flash.App.SystemMonitor;

/// <summary>NativeAOT Win32 CPU and RAM sampler backed by <c>GetSystemTimes</c> and <c>GlobalMemoryStatusEx</c>.</summary>
internal sealed unsafe partial class Win32SystemStatsSampler
{
    private bool _hasBaseline;
    private ulong _prevIdle;
    private ulong _prevKernel;
    private ulong _prevUser;

    /// <summary>Samples current CPU utilization (delta-based) and physical memory usage.</summary>
    public TrayMonitorSnapshot Sample()
    {
        var cpuPercent = SampleCpuPercent();
        var (memPercent, memUsed, memTotal) = SampleMemory();
        return new TrayMonitorSnapshot(cpuPercent, memPercent, memUsed, memTotal, 0UL, 0UL);
    }

    /// <summary>Clears the CPU tick baseline when the monitor stops.</summary>
    public void Reset()
    {
        _hasBaseline = false;
        _prevIdle = 0;
        _prevKernel = 0;
        _prevUser = 0;
    }

    private double SampleCpuPercent()
    {
        FileTime idle;
        FileTime kernel;
        FileTime user;
        if (!GetSystemTimes(&idle, &kernel, &user))
        {
            return 0.0;
        }
        var curIdle = ToUInt64(idle);
        var curKernel = ToUInt64(kernel);
        var curUser = ToUInt64(user);

        var percent = _hasBaseline
            ? TrayMonitorSnapshot.ComputeCpuPercent(_prevIdle, _prevKernel, _prevUser, curIdle, curKernel, curUser)
            : 0.0;

        _prevIdle = curIdle;
        _prevKernel = curKernel;
        _prevUser = curUser;
        _hasBaseline = true;
        return percent;
    }

    private static (double Percent, ulong UsedBytes, ulong TotalBytes) SampleMemory()
    {
        var status = new MemoryStatusEx
        {
            DwLength = (uint)sizeof(MemoryStatusEx),
        };
        if (!GlobalMemoryStatusEx(&status) || status.UllTotalPhys == 0)
        {
            return (0.0, 0UL, 0UL);
        }
        var total = status.UllTotalPhys;
        var avail = Math.Min(status.UllAvailPhys, total);
        var used = total - avail;
        var pct = Math.Clamp((used * 100.0) / total, 0.0, 100.0);
        return (pct, used, total);
    }

    private static ulong ToUInt64(FileTime ft) => ((ulong)ft.DwHighDateTime << 32) | ft.DwLowDateTime;

    [StructLayout(LayoutKind.Sequential)]
    private struct FileTime
    {
        public uint DwLowDateTime;
        public uint DwHighDateTime;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatusEx
    {
        public uint DwLength;
        public uint DwMemoryLoad;
        public ulong UllTotalPhys;
        public ulong UllAvailPhys;
        public ulong UllTotalPageFile;
        public ulong UllAvailPageFile;
        public ulong UllTotalVirtual;
        public ulong UllAvailVirtual;
        public ulong UllAvailExtendedVirtual;
    }

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetSystemTimes(FileTime* lpIdleTime, FileTime* lpKernelTime, FileTime* lpUserTime);

    [LibraryImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GlobalMemoryStatusEx(MemoryStatusEx* lpBuffer);
}
