import Darwin
import Foundation
import Testing

/// Shortcut-to-frame on a busy Mac, held to `LoadBudget`: people run Flash next to builds, browsers
/// and copies, so an idle-machine number alone says little. Runs only when `FLASH_UI_LOAD_REPORT`
/// names the report file (the `mac-ui-load` recipe, run once before each milestone merge); it is
/// not part of `just check`.
enum LoadReport {
    static var reportFile: String? { ProcessInfo.processInfo.environment["FLASH_UI_LOAD_REPORT"] }
    static var isEnabled: Bool { AppUnderTest.isEnabled && reportFile != nil }

    /// The phases to run, in order (the recipe passes a subset while profiling).
    static var phases: [LoadPhase] {
        let names = ProcessInfo.processInfo.environment["FLASH_UI_LOAD_PHASES"] ?? "idle cpu memory disk"
        return names.split(separator: " ").compactMap { LoadPhase(rawValue: String($0)) }
    }

    /// Default show count per phase: 1 first show + 20 warm shows.
    static let defaultShowCount = 21
    /// Shows per phase: one first show and the warm rest.
    static var shows: Int {
        ProcessInfo.processInfo.environment["FLASH_UI_LOAD_SHOWS"].flatMap { Int($0) } ?? defaultShowCount
    }

    /// Optional override for the disk phase's working directory; nil uses a Scratch subfolder.
    static var workFolderOverride: URL? {
        ProcessInfo.processInfo.environment["FLASH_UI_LOAD_DIR"].map { URL(filePath: $0) }
    }

    static func write(_ line: String) {
        print("mac-ui-load: \(line)")
        guard let reportFile else { return }
        appendLine(line, to: URL(filePath: reportFile))
    }
}

/// The busy-Mac budget per phase: people run Flash next to builds and copies, and a show that feels
/// slow there is a miss even when the idle number is fine.
enum LoadBudget {
    static let medianMs = 50.0
    static let p95Ms = 60.0

    /// Why a phase missed the budget, or nil. `warm` is every show after the first.
    static func miss(phase: String, warm: [Double]) -> String? {
        // No warm show means nothing was measured, which must never read as a pass.
        guard !warm.isEmpty else { return "\(phase): no warm shows were measured" }
        let middle = median(warm)
        let tail = p95(warm)
        var over: [String] = []
        if middle > medianMs { over.append("median \(fmt(middle)) ms > \(fmt(medianMs)) ms") }
        if tail > p95Ms { over.append("p95 \(fmt(tail)) ms > \(fmt(p95Ms)) ms") }
        return over.isEmpty ? nil : "\(phase): " + over.joined(separator: ", ")
    }

    /// Nearest rank: the smallest value with at least 95 % of the shows at or below it.
    static func p95(_ values: [Double]) -> Double {
        let sorted = values.sorted()
        guard !sorted.isEmpty else { return 0 }
        return sorted[min(sorted.count - 1, Int((0.95 * Double(sorted.count)).rounded(.up)) - 1)]
    }
}

enum LoadPhase: String {
    /// No added load: the baseline the loaded numbers are read against.
    case idle
    /// One busy loop per logical CPU at the default priority.
    case cpu
    /// The CPU loops plus memory filled with random bytes up to the warn pressure level, never
    /// further: the filler also stops at 21 % free memory or three quarters of the RAM.
    case memory
    /// Copying a 1 GiB file of random bytes over and over.
    case disk
}

/// Every load process this run started, so each one is stopped even when a phase fails. Each one
/// also carries its own deadline (`alarm` survives `exec`), so none outlives a test process that
/// died before its teardown.
final class LoadProcesses {
    private var processes: [Process] = []
    private let deadlineSeconds = 90

    var pids: [pid_t] { processes.filter(\.isRunning).map(\.processIdentifier) }

    /// Starts `arguments` under a perl `alarm`, so the system ends it after the deadline.
    func start(_ arguments: [String]) throws {
        let process = Process()
        process.executableURL = URL(filePath: "/usr/bin/perl")
        process.arguments = ["-e", "alarm shift; exec @ARGV or die", String(deadlineSeconds)] + arguments
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        processes.append(process)
    }

    func stopAll() {
        for process in processes where process.isRunning {
            process.terminate()
        }
        for process in processes {
            process.waitUntilExit()
        }
        processes.removeAll()
    }

    deinit {
        stopAll()
    }
}

/// The memory filler: reads 256 MiB of random bytes at a time (random so the compressor cannot
/// shrink it) and checks after each piece; it stops growing at the kernel's warn level (2), at 21 %
/// free memory or at the cap, whichever comes first, so it never pushes the Mac past warn. Then it
/// writes what it reached to the status file and holds the memory until it is stopped.
private let memoryFiller = #"""
    my ($cap, $floor, $status) = @ARGV;
    my $chunk = 256 << 20;
    my @held;
    my $total = 0;
    open(my $random, '<', '/dev/urandom') or die;
    my $level = 1;
    while ($total + $chunk <= $cap) {
        $level = `/usr/sbin/sysctl -n kern.memorystatus_vm_pressure_level` + 0;
        last if $level >= 2;
        my ($free) = `/usr/bin/memory_pressure -Q` =~ /free percentage: (\d+)/;
        last if defined($free) && $free <= $floor;
        my $buffer = '';
        my $got = 0;
        while ($got < $chunk) {
            my $n = sysread($random, $buffer, $chunk - $got, $got);
            die unless $n;
            $got += $n;
        }
        push @held, $buffer;
        $total += $chunk;
    }
    $level = `/usr/sbin/sysctl -n kern.memorystatus_vm_pressure_level` + 0;
    my ($left) = `/usr/bin/memory_pressure -Q` =~ /free percentage: (\d+)/;
    open(my $out, ">", "$status.part") or die;
    print $out "held_mib=" . ($total >> 20) . " level=$level free_pct=$left\n";
    close($out);
    rename("$status.part", $status) or die;
    sleep 1 while 1;
    """#

/// Copies a 1 GiB random file to a second file in a loop; `dd` forces real reads and writes where
/// `cp` would make an APFS clone and move no data. Each `dd` runs as a child the shell waits for,
/// so a stop (TERM) or the deadline (ALRM) ends the running copy too instead of leaving it behind.
private let diskCopier = #"""
    src="$1/load-src.bin"; dst="$1/load-dst.bin"; status="$2"; bs="$3"; count="$4"; copy=""
    trap '[ -n "$copy" ] && kill "$copy" 2>/dev/null; rm -f "$dst"; exit 0' TERM ALRM
    dd if=/dev/urandom of="$src" bs="${bs}m" count="$count" 2>/dev/null & copy=$!; wait "$copy"
    echo started > "$status.part" && mv "$status.part" "$status"
    while :; do dd if="$src" of="$dst" bs="${bs}m" count="$count" 2>/dev/null & copy=$!; wait "$copy"; rm -f "$dst"; done
    """#

@Suite(.enabled(if: LoadReport.isEnabled), .serialized)
struct ShowUnderLoad {
    /// 20 areas in `ScratchTree.make` produce a ~2 000-entry index, matching the main suite's tree.
    private static let loadTreeAreas = 20
    /// Memory filler stops at 21% free RAM or 3/4 of physical memory, never pushing past warn.
    private static let memoryFreeFloorPercent = 21
    private static let memoryCapNumerator: UInt64 = 3
    private static let memoryCapDenominator: UInt64 = 4
    /// Disk copier transfers a 1 GiB file in 4 MiB blocks.
    private static let diskBlockSizeMiB = 4
    private static let diskBlockCount = 256
    private static let diskFileMiB = diskBlockSizeMiB * diskBlockCount
    /// Brief settle between load phases so the previous phase's load dissipates.
    private static let interPhaseSettleUs: useconds_t = 2_000_000
    /// Timeouts for initial file index readiness and load-generator ramp-up.
    private static let indexReadyTimeoutSeconds: Double = 60
    private static let loadStartTimeoutSeconds: Double = 60
    private static let loadRampTimeoutSeconds: Double = 10
    /// Minimum CPU time per `yes` worker proving the CPU loops are actively scheduled.
    private static let cpuRampThresholdNs: UInt64 = 50_000_000

    @Test(.enabled(if: LoadReport.isEnabled), .timeLimit(.minutes(5)))
    func shortcutToFrameUnderLoad() throws {
        try AppUnderTest.preflight()
        let scratch = Scratch("load")
        // The busy-Mac gate holds with file search on: a 2 000-entry index built and its stream running.
        let tree = try ScratchTree.make(in: scratch.url, areas: Self.loadTreeAreas)
        let flash = try AppUnderTest.start(
            data: scratch.path("data"), config: baseConfig(home: filesConfig(tree)), cache: scratch.path("cache"),
            timing: scratch.path("timing.log"),
            extra: suiteArguments + ["--files", "on", "--fda-override", "denied"])
        let loads = LoadProcesses()
        let work = LoadReport.workFolderOverride ?? scratch.path("load-work")
        defer {
            loads.stopAll()
            AppUnderTest.terminate(flash.pid)
            for name in [
                "load-src.bin", "load-dst.bin", "load-memory.status", "load-memory.status.part", "load-disk.status",
                "load-disk.status.part",
            ] {
                try? FileManager.default.removeItem(at: work.appending(path: name))
            }
        }
        guard flash.timing.waitForLine("index state=3", seconds: Self.indexReadyTimeoutSeconds) != nil else {
            throw UIFailure(
                "the load instance's file index was not ready within \(Int(Self.indexReadyTimeoutSeconds)) s")
        }
        try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        var misses: [String] = []
        for phase in LoadReport.phases {
            let detail = try startLoad(phase, loads: loads, work: work)
            let shows = try measureShows(flash, count: LoadReport.shows)
            loads.stopAll()
            LoadReport.write(summary(phase, shows: shows, detail: detail))
            if let miss = LoadBudget.miss(phase: phase.rawValue, warm: shows.dropFirst().map(\.totalMs)) {
                misses.append(miss)
            }
            for (index, show) in shows.enumerated() {
                LoadReport.write(
                    "\(phase.rawValue) show \(index) total_ms=\(fmt(show.totalMs)) delivery_ms=\(fmt(show.deliveryMs)) key_to_callback_ms=\(fmt(ms(show.timestampNs - show.keyNs))) frames_ahead=\(fmt(Double(show.targetNs - show.timestampNs) / Double(max(show.durationNs, 1))))"
                )
            }
            for line in flash.timing.lines(prefix: "show-work ").suffix(shows.count) {
                LoadReport.write("\(phase.rawValue) \(line)")
            }
            // Lets the machine settle before the next phase's load starts.
            usleep(Self.interPhaseSettleUs)
        }
        // Judged after every phase is in the report, so a miss still leaves the full numbers.
        for miss in misses {
            LoadReport.write("over budget \(miss)")
        }
        #expect(misses.isEmpty, "over the busy-Mac budget: \(misses.joined(separator: "; "))")
    }

    /// Starts the phase's load and waits until it is at full strength; returns what it reached.
    private func startLoad(_ phase: LoadPhase, loads: LoadProcesses, work: URL) throws -> String {
        let cpus = ProcessInfo.processInfo.activeProcessorCount
        switch phase {
        case .idle:
            return ""
        case .cpu:
            try startBusyLoops(cpus, loads: loads)
            let workerPIDs = loads.pids
            _ = AXReader.wait(Self.loadRampTimeoutSeconds) {
                workerPIDs.allSatisfy { (Rusage.read(pid: $0)?.cpuNanoseconds ?? 0) >= Self.cpuRampThresholdNs }
            }
            return "loops=\(cpus)"
        case .memory:
            try startBusyLoops(cpus, loads: loads)
            let status = work.appending(path: "load-memory.status")
            try? FileManager.default.removeItem(at: status)
            let cap = ProcessInfo.processInfo.physicalMemory / Self.memoryCapDenominator * Self.memoryCapNumerator
            try loads.start([
                "/usr/bin/perl", "-e", memoryFiller, String(cap), String(Self.memoryFreeFloorPercent),
                status.path(percentEncoded: false),
            ])
            guard
                AXReader.wait(
                    Self.loadStartTimeoutSeconds,
                    { FileManager.default.fileExists(atPath: status.path(percentEncoded: false)) })
            else { throw UIFailure("the memory filler did not report within \(Int(Self.loadStartTimeoutSeconds)) s") }
            let state = (try? String(contentsOf: status, encoding: .utf8)) ?? ""
            return "loops=\(cpus) \(state.trimmingCharacters(in: .whitespacesAndNewlines))"
        case .disk:
            let status = work.appending(path: "load-disk.status")
            let dst = work.appending(path: "load-dst.bin")
            try? FileManager.default.removeItem(at: status)
            try loads.start([
                "/bin/sh", "-c", diskCopier, "sh", work.path(percentEncoded: false), status.path(percentEncoded: false),
                String(Self.diskBlockSizeMiB), String(Self.diskBlockCount),
            ])
            guard
                AXReader.wait(
                    Self.loadStartTimeoutSeconds,
                    { FileManager.default.fileExists(atPath: status.path(percentEncoded: false)) })
            else { throw UIFailure("the disk copier did not start within \(Int(Self.loadStartTimeoutSeconds)) s") }
            _ = AXReader.wait(Self.loadRampTimeoutSeconds) {
                ((try? FileManager.default.attributesOfItem(atPath: dst.path(percentEncoded: false))[.size] as? Int64)
                    ?? 0) > 0
            }
            return "file_mib=\(Self.diskFileMiB)"
        }
    }

    private func startBusyLoops(_ count: Int, loads: LoadProcesses) throws {
        for _ in 0..<count {
            try loads.start(["/usr/bin/yes"])
        }
    }

    private func summary(_ phase: LoadPhase, shows: [ShowSample], detail: String) -> String {
        let totals = shows.map(\.totalMs)
        let warm = Array(totals.dropFirst()).sorted()
        let p95 = LoadBudget.p95(warm)
        let load = loadAverage()
        return
            "\(phase.rawValue) first_ms=\(fmt(totals.first ?? 0)) median_ms=\(fmt(median(warm))) p95_ms=\(fmt(p95)) max_ms=\(fmt(warm.last ?? 0)) render_median_ms=\(fmt(median(Array(shows.dropFirst().map(\.renderMs))))) shows=\(shows.count) load1=\(load) \(detail)"
    }

    private func loadAverage() -> String {
        var loads = [Double](repeating: 0, count: 3)
        guard getloadavg(&loads, 3) > 0 else { return "?" }
        return fmt(loads[0])
    }
}
