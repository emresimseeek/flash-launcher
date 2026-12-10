import Darwin

/// Shared byte-to-MiB divisor for footprint and memory reports.
let bytesPerMiB = 1_048_576.0

/// Converts a byte count to mebibytes.
func bytesToMB(_ bytes: UInt64) -> Double {
    Double(bytes) / bytesPerMiB
}

/// Converts a signed byte delta to mebibytes.
func bytesToMB(_ bytes: Int64) -> Double {
    Double(bytes) / bytesPerMiB
}

/// Converts nanoseconds to milliseconds.
func nsToMs(_ nanoseconds: UInt64) -> Double {
    Double(nanoseconds) / 1e6
}

/// One `proc_pid_rusage` reading (libproc.h, sys/resource.h `RUSAGE_INFO_V4`).
struct Rusage {
    var userTicks: UInt64
    var systemTicks: UInt64
    var idleWakeups: UInt64
    var footprintBytes: UInt64
    /// `ri_billed_energy`, reported only.
    var billedEnergy: UInt64 = 0

    static func read(pid: pid_t) -> Rusage? {
        var info = rusage_info_v4()
        let status = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
        }
        guard status == 0 else { return nil }
        return Rusage(
            userTicks: info.ri_user_time, systemTicks: info.ri_system_time, idleWakeups: info.ri_pkg_idle_wkups,
            footprintBytes: info.ri_phys_footprint, billedEnergy: info.ri_billed_energy)
    }

    /// CPU time in nanoseconds. The header states no unit for `ri_user_time`; the secondary sources
    /// treat it as Mach ticks, converted with `mach_timebase_info` as QA1398 shows
    /// (`elapsed * numer / denom`). `cpuUnitsAreMachTicks()` checks that reading on this Mac.
    static func nanoseconds(_ ticks: UInt64) -> UInt64 {
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        guard base.denom != 0 else { return ticks }
        return UInt64((Double(ticks) * Double(base.numer) / Double(base.denom)).rounded())
    }

    var cpuNanoseconds: UInt64 {
        Rusage.nanoseconds(userTicks + systemTicks)
    }

    /// Spins this process for about 200 ms of CPU and checks that the converted rusage delta says
    /// so; a unit mistake would be off by the timebase factor (41.7 on Apple silicon).
    static func cpuUnitsAreMachTicks() -> (isMachTicks: Bool, measuredMs: Double) {
        guard let before = read(pid: getpid()) else { return (false, 0) }
        let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        var sink: UInt64 = 0
        while clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - start < 200_000_000 {
            sink &+= 1
        }
        guard let after = read(pid: getpid()), sink > 0 else { return (false, 0) }
        let measured = nsToMs(after.cpuNanoseconds - before.cpuNanoseconds)
        return (measured >= 180 && measured <= 400, measured)
    }
}
