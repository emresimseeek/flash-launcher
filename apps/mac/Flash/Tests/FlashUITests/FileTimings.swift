import Carbon.HIToolbox
import Foundation

/// Default timeout for a file index scan to reach `index state=3`.
let indexReadyTimeoutS: Double = 60
/// Short files-block wait used during untimed warm-up and fast-block comparisons.
let untimedFilesWaitS: Double = 0.2

/// Waits up to `seconds` for `flash` to emit `index state=3` with `entries=<entries> `.
func waitForReadyIndex(_ flash: LaunchedFlash, entries: Int, seconds: Double = indexReadyTimeoutS) -> Bool {
    let want = "entries=\(entries) "
    return AXReader.wait(seconds) {
        flash.timing.lines(prefix: "index state=3").contains { $0.contains(want) }
    }
}

/// Parses `scan start t=` and `scan end t=... cpu_ns=...` into wall and CPU seconds (-1 if absent).
func scanTimes(_ flash: LaunchedFlash) -> (wallS: Double, cpuS: Double) {
    let start = flash.timing.lines(prefix: "scan start t=").first.flatMap {
        UInt64($0.dropFirst("scan start t=".count))
    }
    let endFields = flash.timing.lines(prefix: "scan end t=").first.map(TimingLog.fields)
    let end = endFields?["t"].flatMap { UInt64($0) }
    let wallS = start.flatMap { s in end.map { Double($0 &- s) / 1e9 } } ?? -1
    let cpuS = endFields?["cpu_ns"].flatMap { Double($0) }.map { $0 / 1e9 } ?? -1
    return (wallS, cpuS)
}

/// The `scanned=` counts of a Flash instance's SCANNING lines, in order.
func scannedCounts(_ flash: LaunchedFlash) -> [UInt64] {
    flash.timing.lines(prefix: "index state=2").compactMap { TimingLog.fields($0)["scanned"].flatMap { UInt64($0) } }
}

let rootQueries = ["pla", "not", "bud", "fla", "par", "are", "oze", "pln", "nte", "bdg"]

struct RowsLine {
    var queryNo: UInt64
    var typedNs: UInt64
    var targetNs: UInt64
    var deliveredNs: UInt64
    var builtNs: UInt64
    var block: String
}

func rowsFields(_ line: String) -> RowsLine? {
    let parts = line.split(separator: " ")
    guard parts.count >= 6, let queryNo = UInt64(parts[1]), let typedNs = UInt64(parts[2]),
        let targetNs = UInt64(parts[3]), let deliveredNs = UInt64(parts[4]), let builtNs = UInt64(parts[5])
    else { return nil }
    let block = TimingLog.fields(line)["block"] ?? "?"
    return RowsLine(
        queryNo: queryNo, typedNs: typedNs, targetNs: targetNs, deliveredNs: deliveredNs, builtNs: builtNs,
        block: block)
}

/// The parts of a list of fast-block lines, as medians in ms: key to text change, text change to
/// the block on main, main to rows built, built to the frame.
struct BlockParts {
    var key: [Double] = []
    var search: [Double] = []
    var build: [Double] = []
    var frame: [Double] = []

    mutating func add(_ line: RowsLine, postedNs: UInt64) {
        let span = { (from: UInt64, to: UInt64) in ms(Int64(bitPattern: to &- from)) }
        key.append(span(postedNs, line.typedNs))
        search.append(span(line.typedNs, line.deliveredNs))
        build.append(span(line.deliveredNs, line.builtNs))
        frame.append(span(line.builtNs, line.targetNs))
    }

    mutating func append(_ other: BlockParts) {
        key += other.key
        search += other.search
        build += other.build
        frame += other.frame
    }

    func text(_ label: String) -> String {
        "\(label)_key_ms=\(fmt(median(key))) \(label)_search_ms=\(fmt(median(search))) \(label)_build_ms=\(fmt(median(build))) \(label)_frame_ms=\(fmt(median(frame)))"
    }
}

typealias RootTimes = (fast: [Double], files: [Double], missed: Int, parts: BlockParts, sameFrame: Int)

/// Two rounds of the 10 root queries on one Flash instance.
struct RootRounds {
    var fast: [Double]
    var parts: BlockParts
    var sameFrame: Int

    init(_ first: RootTimes, _ second: RootTimes) {
        fast = first.fast + second.fast
        parts = first.parts
        parts.append(second.parts)
        sameFrame = first.sameFrame + second.sameFrame
    }
}

/// The 10 three-letter root queries: posted third key -> the frame with its fast block and the
/// frame with its files block, in ms; a files block that never came within `filesWait` is missed.
func rootQueryTimes(_ flash: LaunchedFlash, key: Int, filesWait: Double = 1) throws -> RootTimes {
    try showFiles(flash, key: key)
    var parts = BlockParts()
    var sameFrame = 0
    var fast: [Double] = []
    var files: [Double] = []
    var missed = 0
    for query in rootQueries {
        try clearQuery(flash)
        let prefix = String(query.prefix(2))
        let beforePrefix = flash.timing.lines(prefix: "rows ").compactMap(rowsFields).map(\.queryNo).max() ?? 0
        try typeText(flash, prefix)
        _ = AXReader.wait(2) {
            AXReader.queryValue(pid: flash.pid) == prefix
                && (flash.timing.lines(prefix: "rows ").compactMap(rowsFields).map(\.queryNo).max() ?? 0) > beforePrefix
        }
        let seen = flash.timing.lines(prefix: "rows ").compactMap(rowsFields).map(\.queryNo).max() ?? 0
        var postedNs: UInt64 = 0
        try postToQuery(flash, String(query.suffix(1))) {
            postedNs = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            try? KeyPoster.text(String(query.suffix(1)))
        }
        var fastLine: RowsLine?
        var filesAtNs: UInt64?
        _ = AXReader.wait(filesWait) {
            let mine = flash.timing.lines(prefix: "rows ").compactMap(rowsFields).filter { $0.queryNo > seen }
            fastLine = mine.first { $0.block == "fast" }
            filesAtNs = mine.first { $0.block == "files" }?.targetNs
            return fastLine != nil && filesAtNs != nil
        }
        if fastLine == nil {
            _ = AXReader.wait(1) {
                fastLine = flash.timing.lines(prefix: "rows ").compactMap(rowsFields).first {
                    $0.queryNo > seen && $0.block == "fast"
                }
                return fastLine != nil
            }
        }
        guard let fastLine else { throw UIFailure("no fast block frame for the root query \(query)") }
        fast.append(ms(Int64(bitPattern: fastLine.targetNs &- postedNs)))
        parts.add(fastLine, postedNs: postedNs)
        if let filesAtNs {
            if filesAtNs == fastLine.targetNs { sameFrame += 1 }
            files.append(ms(Int64(bitPattern: filesAtNs &- postedNs)))
        } else {
            missed += 1
        }
    }
    try leaveFiles(flash)
    return (fast, files, missed, parts, sameFrame)
}
