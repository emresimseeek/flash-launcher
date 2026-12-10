import Darwin

/// Wall and main-thread CPU time of the parts of one show, for timing mode: a slow show is either
/// work on the main thread (CPU close to wall) or waiting on the scheduler or the window server
/// (wall far above CPU), and the two need different fixes.
struct ShowWork {
    private let isEnabled: Bool
    private var wall: [UInt64] = []
    private var cpu: [UInt64] = []

    init(isEnabled: Bool) {
        self.isEnabled = isEnabled
        mark()
    }

    mutating func mark() {
        guard isEnabled else { return }
        wall.append(uptimeNanoseconds())
        cpu.append(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID))
    }

    /// `<wall> <cpu>` in nanoseconds for each part between two marks: before ordering the panel
    /// front, ordering it front, and after.
    var line: String {
        guard wall.count > 1 else { return "" }
        return (1..<wall.count).map { "\(wall[$0] - wall[$0 - 1]) \(cpu[$0] - cpu[$0 - 1])" }
            .joined(separator: " ")
    }
}
