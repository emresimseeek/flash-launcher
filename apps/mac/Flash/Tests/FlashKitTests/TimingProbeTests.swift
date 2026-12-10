import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// The timing log is written from main by every component; under a busy disk one `write(2)` took
/// 100-300 ms (mac-ui-load, 0.11), and the line written when the panel became key held the show
/// that long. These pin that a probe line never waits for the disk on the caller's thread.
@MainActor
@Suite struct TimingProbeTests {
    /// What the sink saw: the bytes, and whether it ran on main.
    final class Recorder: Sendable {
        let lines = Mutex<[String]>([])
        let onMain = Mutex<[Bool]>([])
        let release = DispatchSemaphore(value: 0)
        let blocks: Bool

        init(blocks: Bool) {
            self.blocks = blocks
        }

        func sink(_ data: Data) {
            onMain.withLock { $0.append(Thread.isMainThread) }
            // A disk that does not answer: the write sits here until the test lets it go.
            if blocks { _ = release.wait(timeout: .now() + .seconds(5)) }
            lines.withLock { $0.append(String(decoding: data, as: UTF8.self)) }
        }
    }

    @Test func aWriteReturnsBeforeTheDiskAnswers() {
        let recorder = Recorder(blocks: true)
        let probe = TimingProbe(sink: { recorder.sink($0) })
        let start = uptimeNanoseconds()
        probe.write("keys flash_window=1")
        let elapsed = uptimeNanoseconds() - start
        #expect(elapsed < 1_000_000_000, "the write waited \(elapsed) ns for the sink")
        recorder.release.signal()
        probe.flush()
        #expect(recorder.lines.withLock { $0 } == ["keys flash_window=1\n"])
        #expect(recorder.onMain.withLock { $0 } == [false], "the file write ran on main")
    }

    @Test func linesKeepTheOrderTheyWereWrittenIn() {
        let recorder = Recorder(blocks: false)
        let probe = TimingProbe(sink: { recorder.sink($0) })
        let written = (0..<200).map { "line \($0)" }
        for line in written {
            probe.write(line)
        }
        probe.flush()
        #expect(recorder.lines.withLock { $0 } == written.map { $0 + "\n" })
    }

    @Test func aFileProbeHoldsEveryLineAfterAFlush() throws {
        let scratch = Scratch("timing-probe")
        let file = scratch.url.appending(path: "timing.log")
        let probe = TimingProbe(file: file)
        #expect(probe.isEnabled)
        probe.write("settled")
        probe.write("show 1 2 3 4 5")
        probe.flush()
        #expect(try String(contentsOf: file, encoding: .utf8) == "settled\nshow 1 2 3 4 5\n")
    }

    @Test func aProbeWithoutAFileWritesNothingAndFlushesAtOnce() {
        let probe = TimingProbe(file: nil)
        #expect(!probe.isEnabled)
        let start = ContinuousClock.now
        probe.write("settled")
        probe.flush()
        #expect(ContinuousClock.now - start < .milliseconds(50))
    }
}
