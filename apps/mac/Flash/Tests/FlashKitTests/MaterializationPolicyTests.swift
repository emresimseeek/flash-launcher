import Darwin
import FlashTestSupport
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class RecordingMaterializationPolicy: MaterializationPolicy {
    enum Call: Equatable {
        case get
        case set(Int32)
    }

    private struct State {
        var getQueue: [Int32]
        var fallbackGet: Int32
        var setResult: Int32
        var calls: [Call] = []
    }

    private let state: Mutex<State>

    init(returning initial: Int32 = IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT, setResult: Int32 = 0) {
        state = Mutex(State(getQueue: [], fallbackGet: initial, setResult: setResult))
    }

    init(getSequence: [Int32], setResult: Int32 = 0) {
        state = Mutex(
            State(
                getQueue: getSequence, fallbackGet: IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT, setResult: setResult))
    }

    var calls: [Call] { state.withLock { $0.calls } }

    func get() -> Int32 {
        state.withLock { state in
            state.calls.append(.get)
            if !state.getQueue.isEmpty {
                return state.getQueue.removeFirst()
            }
            return state.fallbackGet
        }
    }

    func set(_ policy: Int32) -> Int32 {
        state.withLock { state in
            state.calls.append(.set(policy))
            return state.setResult
        }
    }
}

@Suite struct MaterializationPolicyTests {
    @Test func diskStatTurnsMaterializationOffAroundEachRead() throws {
        let scratch = Scratch("materialization-read")
        let file = scratch.url.appending(path: "sample.txt")
        try Data("hello".utf8).write(to: file)
        let path = file.path(percentEncoded: false)

        let policy = RecordingMaterializationPolicy(returning: IOPOL_MATERIALIZE_DATALESS_FILES_ON)
        let diskStat = SystemDiskStat(policy: policy, failures: MaterializationFailureLog())
        let entry = diskStat.lstat(path)

        #expect(entry == DiskEntry(isDirectory: false, isLink: false, isDataless: false))
        #expect(
            policy.calls == [
                .get,
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_OFF),
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_ON),
            ])
    }

    @Test func diskStatRestoresAnOnPolicy() throws {
        let scratch = Scratch("materialization-restore-on")
        let file = scratch.url.appending(path: "a.txt")
        try Data().write(to: file)

        let policy = RecordingMaterializationPolicy(returning: IOPOL_MATERIALIZE_DATALESS_FILES_ON)
        let diskStat = SystemDiskStat(policy: policy, failures: MaterializationFailureLog())
        _ = diskStat.lstat(file.path(percentEncoded: false))

        #expect(policy.calls.last == .set(IOPOL_MATERIALIZE_DATALESS_FILES_ON))
    }

    @Test func diskStatRestoresADefaultPolicy() throws {
        let scratch = Scratch("materialization-restore-default")
        let file = scratch.url.appending(path: "b.txt")
        try Data().write(to: file)

        let policy = RecordingMaterializationPolicy(returning: IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT)
        let diskStat = SystemDiskStat(policy: policy, failures: MaterializationFailureLog())
        _ = diskStat.lstat(file.path(percentEncoded: false))

        #expect(policy.calls.last == .set(IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT))
    }

    @Test func anUnknownOrFailedReadRestoresDefault() {
        let policy = RecordingMaterializationPolicy(getSequence: [-1, IOPOL_MATERIALIZE_DATALESS_FILES_ORIG])
        let failures = MaterializationFailureLog()
        let first = withMaterializationOff(policy, failures: failures) { 10 }
        let second = withMaterializationOff(policy, failures: failures) { 20 }

        #expect(first == 10)
        #expect(second == 20)
        #expect(failures.count == 2)
        #expect(
            policy.calls == [
                .get,
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_OFF),
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT),
                .get,
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_OFF),
                .set(IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT),
            ])
    }

    @Test func aFailedPolicyCallIsLoggedOnce() throws {
        let scratch = Scratch("materialization-log-once")
        let file = scratch.url.appending(path: "c.txt")
        try Data().write(to: file)
        let path = file.path(percentEncoded: false)

        let policy = RecordingMaterializationPolicy(returning: IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT, setResult: -1)
        let log = RecordingLogSink()
        let failures = MaterializationFailureLog()
        let diskStat = SystemDiskStat(policy: policy, log: log, failures: failures)

        #expect(diskStat.lstat(path) != nil)
        #expect(diskStat.lstat(path) != nil)
        let datalessLines = log.lines.filter { $0.contains("dataless") }
        #expect(datalessLines.count == 1)
        #expect(failures.count == 4)
    }

    @Test func theRealPolicyIsOffInsideTheCall() {
        struct Observed: Sendable {
            var untouchedBefore: Int32 = -99
            var untouchedInside: Int32 = -99
            var untouchedAfter: Int32 = -99
            var onBefore: Int32 = -99
            var onInside: Int32 = -99
            var onAfter: Int32 = -99
        }

        let box = Mutex(Observed())
        let done = DispatchSemaphore(value: 0)
        // Run on a dedicated thread we own so we never mutate a DispatchQueue pool thread.
        let worker = Thread {
            let getPolicy: () -> Int32 = {
                getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
            }
            let untouchedBefore = getPolicy()
            let untouchedInside = withMaterializationOff { getPolicy() }
            let untouchedAfter = getPolicy()

            _ = setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, IOPOL_MATERIALIZE_DATALESS_FILES_ON)
            let onBefore = getPolicy()
            let onInside = withMaterializationOff { getPolicy() }
            let onAfter = getPolicy()
            _ = setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD,
                IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT)

            box.withLock { observed in
                observed.untouchedBefore = untouchedBefore
                observed.untouchedInside = untouchedInside
                observed.untouchedAfter = untouchedAfter
                observed.onBefore = onBefore
                observed.onInside = onInside
                observed.onAfter = onAfter
            }
            done.signal()
        }
        worker.start()
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        let observed = box.withLock { $0 }
        #expect(observed.untouchedBefore == IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT)
        #expect(observed.untouchedInside == IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        #expect(observed.untouchedAfter == IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT)
        #expect(observed.onBefore == IOPOL_MATERIALIZE_DATALESS_FILES_ON)
        #expect(observed.onInside == IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        #expect(observed.onAfter == IOPOL_MATERIALIZE_DATALESS_FILES_ON)
    }
}
