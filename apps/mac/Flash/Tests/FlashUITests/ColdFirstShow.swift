import Foundation
import Testing

/// The eight pins of the empty window the cold and warm shows are measured with: four Flash
/// commands, three system commands and one app, so both icon kinds are drawn.
let eightPins = [
    "commands:clipboard.history", "commands:flash.settings", "commands:flash.reload_apps", "commands:flash.quit",
    "commands:system.lock", "commands:system.sleep", "commands:system.empty_trash", "apps:com.apple.Safari",
]

func eightPinsConfig(files: ScratchTree? = nil) -> String {
    baseConfig(
        home: "[home]\npins = [\(eightPins.map { "\"\($0)\"" }.joined(separator: ", "))]\n"
            + (files.map(filesConfig) ?? ""))
}

/// One Flash started with eight pins, settled, then shown once cold and twice warm.
struct ColdShow {
    var show: ShowSample
    var work: String
    var warmMs: [Double]
}

/// Starts Flash on `data` (eight pins written first), waits until it settled, measures the first
/// show after the launch and two warm ones. The caller terminates the returned Flash.
/// `files` keeps the main instance's file search on over its tree.
func measureColdShow(
    data: URL, cache: URL, timing: URL, files: ScratchTree? = nil, beforeShow: (LaunchedFlash) -> Void = { _ in }
) throws -> (LaunchedFlash, ColdShow) {
    let flash = try AppUnderTest.start(
        data: data, config: eightPinsConfig(files: files), cache: cache, timing: timing,
        extra: suiteArguments + (files == nil ? [] : mainFilesArguments))
    do {
        // A launch whose pins did not load would show a short window and pass for the wrong reason.
        guard AXReader.wait(5, { flash.timing.lines(prefix: "home ").contains { $0.contains("pinned=8") } }) else {
            throw UIFailure("the first empty-window build after the launch did not hold eight pins")
        }
        beforeShow(flash)
        let shows = try measureShows(flash, count: 3)
        let work = flash.timing.lines(prefix: "show-work ").first ?? ""
        // Read after the measured shows, so no AX call lands inside them.
        _ = try showPanel(flash)
        let pinned = AXReader.wait({ rows(under: "Pinned", flash).count == 8 })
        try hidePanel(flash)
        guard pinned else { throw UIFailure("the measured window did not list eight pinned rows") }
        return (flash, ColdShow(show: shows[0], work: work, warmMs: shows.dropFirst().map(\.totalMs)))
    } catch {
        AppUnderTest.terminate(flash.pid)
        throw error
    }
}

/// Repeats the cold show on fresh launches while profiling (`FLASH_UI_COLD_RUNS=<n>`); not part
/// of `just check`, which measures one cold show inside the real-app suite.
enum ColdShowProbe {
    static var runs: Int? { ProcessInfo.processInfo.environment["FLASH_UI_COLD_RUNS"].flatMap { Int($0) } }
    static var isEnabled: Bool { AppUnderTest.isEnabled && runs != nil }
}

@Suite(.enabled(if: ColdShowProbe.isEnabled), .serialized)
struct ColdFirstShowProbe {
    /// `FLASH_UI_COLD_PIDFILE` gets the settled Flash's pid and the show waits
    /// `FLASH_UI_COLD_PAUSE` seconds, so a profiler can attach before the first show.
    static func waitForProfiler(_ flash: LaunchedFlash) {
        let environment = ProcessInfo.processInfo.environment
        if let file = environment["FLASH_UI_COLD_PIDFILE"] {
            try? "\(flash.pid)\n".write(toFile: file, atomically: true, encoding: .utf8)
        }
        if let pause = environment["FLASH_UI_COLD_PAUSE"].flatMap({ UInt32($0) }) {
            sleep(pause)
        }
    }

    /// Brief pause between consecutive cold-show launches so teardown finishes cleanly.
    private static let interRunSettleUs: useconds_t = 1_000_000

    @Test(.enabled(if: ColdShowProbe.isEnabled), .timeLimit(.minutes(10)))
    func coldFirstShowWithEightPins() throws {
        try AppUnderTest.preflight()
        let scratch = Scratch("cold")
        // A cache folder shared by the runs, as a relaunch on the user's Mac finds it, after one
        // launch that fills it.
        let cache = scratch.path("cache")
        var firsts: [Double] = []
        for run in 0..<(ColdShowProbe.runs ?? 0) {
            // `FLASH_UI_COLD_FRESH_CACHE` starts every run with an empty icon cache, as a first launch.
            let fresh = ProcessInfo.processInfo.environment["FLASH_UI_COLD_FRESH_CACHE"] != nil
            let (flash, cold) = try measureColdShow(
                data: scratch.path("data\(run)"), cache: fresh ? scratch.path("cache\(run)") : cache,
                timing: scratch.path("timing\(run).log"), beforeShow: Self.waitForProfiler)
            AppUnderTest.terminate(flash.pid)
            firsts.append(cold.show.totalMs)
            print(
                "cold-probe run=\(run) first_ms=\(fmt(cold.show.totalMs)) delivery_ms=\(fmt(cold.show.deliveryMs)) render_ms=\(fmt(cold.show.renderMs)) warm_ms=\(cold.warmMs.map(fmt).joined(separator: ",")) \(cold.work)"
            )
            usleep(Self.interRunSettleUs)
        }
        print("cold-probe firsts=\(firsts.map(fmt).joined(separator: ",")) median=\(fmt(median(firsts)))")
    }
}
