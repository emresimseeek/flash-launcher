import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// Test folders live in the package's own (gitignored) .build folder, not in the system temp dir.
private func tempDirectory(_ name: String) -> URL {
    heldDirectory(name)
}

@Suite struct BridgeTests {
    // Flash_version is the ABI version; the crate version moved to buildVersion.
    @Test func versionsAreTheAbiAndTheBuild() throws {
        #expect(try Flash.abiVersion() == 1)
        #expect(try Flash.abiVersion() == UInt32(FLASH_ABI_VERSION))
        #expect(try Flash.buildVersion() == "0.3.6")
    }

    // The new numbers and the event payload size, as the header has them.
    @Test func newKindsAndTheDanglingPayloadSize() {
        #expect(FLASH_ACTION_KIND_PASTE_CALC_RESULT.rawValue == 9)
        #expect(FLASH_ACTION_KIND_REVEAL_FILE.rawValue == 10)
        #expect(FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED.rawValue == 6)
        #expect(MemoryLayout<FlashShortcutsDangling>.size == 16)
        #expect(MemoryLayout<FlashShortcutsDangling>.size == Int(FLASH_SHORTCUTS_DANGLING_V1_SIZE))
        #expect(MemoryLayout<FlashQueryRecord>.size == 8)
        #expect(FLASH_LIST_KIND_QUERY_HISTORY.rawValue == 18)
        #expect(FLASH_ROW_ACTION_FLAG_TERTIARY == 8)
        #expect(Core.Features.tertiaryKey.rawValue == UInt64(FLASH_CONFIG_FLAG_TERTIARY_KEY))
    }

    // A kind no build sends yet is dropped without reading or freeing its
    // payload, whose owner the wrapper cannot know. Freeing these stack bytes would crash the run.
    @Test @MainActor func anUnknownEventKindIsNeitherReadNorFreed() async {
        let seen = SeenEvents()
        let box = Unmanaged.passRetained(HandlerBox { _ in seen.count.withLock { $0 += 1 } })
        defer { box.release() }
        var payload = [UInt8](repeating: 0x5A, count: 64)
        payload.withUnsafeMutableBytes { eventCallback(box.toOpaque(), 99, UnsafeRawPointer($0.baseAddress)) }
        // A delivery would hop to the main queue; let one turn of it run first.
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        #expect(payload.allSatisfy { $0 == 0x5A })
        #expect(seen.count.withLock { $0 } == 0)
    }

    @Test(arguments: 1...10)
    func forcedErrorThrowsItsKind(raw: UInt32) throws {
        let kind = try #require(FlashErrorKind(rawValue: raw))
        let error = #expect(throws: FlashError.self) { try Flash.testForceError(kind: raw) }
        #expect(error?.kind == kind)
        #expect(error?.message == "forced error")
    }

    @Test func forcedErrorKindZeroIsInvalid() {
        let error = #expect(throws: FlashError.self) { try Flash.testForceError(kind: 0) }
        #expect(error?.kind == .invalidArgument)
    }

    @Test func forcedPanicIsInternalAndSurvivable() throws {
        let error = #expect(throws: FlashError.self) { try Flash.testForcePanic() }
        #expect(error?.kind == .internal)
        #expect(error?.details.contains("forced panic") == true)
        #expect(try Flash.buildVersion() == "0.3.6")
    }

    @Test func migratorCommandJSONFormatsAndPreviewRoundTrip() throws {
        let core = try Core(dataDirectory: tempDirectory("migrator")) { _ in }
        let formatsJSON = try core.migratorCommandJSON(#"{"op":"formats"}"#)
        #expect(formatsJSON.contains("\"launcher_archive\""))
        #expect(formatsJSON.contains("\"window_layouts\""))
        let previewJSON = try core.migratorCommandJSON(
            #"{"op":"preview","content":"{\"snippets\":[{\"name\":\"Sig\",\"keyword\":\";sig\",\"text\":\"Hi\"}]}"}"#
        )
        #expect(previewJSON.contains("\"detected_format\":\"launcher_archive\""))
        #expect(previewJSON.contains("\"snippets\":1"))
    }

    @Test func dummyBlockReadsInPlace() throws {
        #expect(MemoryLayout<FlashResultHeader>.size == 32)
        #expect(MemoryLayout<FlashResultRecord>.size == 52)
        let core = try Core(dataDirectory: tempDirectory("dummy")) { _ in }
        let block = try core.testDummyResults()
        #expect(block.layoutVersion == 2)
        #expect(block.count == 3)
        #expect(block.queryNo == 42)
        #expect(block.blockNo == 0)

        let safari = try block.record(at: 0)
        #expect(safari.slot == 0)
        #expect(safari.plugin == UInt16(FLASH_PLUGIN_APPS))
        #expect(safari.kind == 0)
        #expect(safari.score == 1.0)
        #expect(safari.title == "Safari")
        #expect(safari.subtitle == "/Applications/Safari.app")
        #expect(safari.iconKey == "apps:com.apple.Safari")
        #expect(safari.accessory == "Application")
        #expect(safari.matches.map { [$0.0, $0.1] } == [[0, 1]])

        let slack = try block.record(at: 1)
        #expect(slack.slot == 1)
        #expect(slack.score == 0.5)
        #expect(slack.title == "Slack")
        #expect(slack.subtitle == "/Applications/Slack.app")
        #expect(slack.iconKey == "apps:com.tinyspeck.slackmacgap")
        #expect(slack.accessory == "Application")
        #expect(slack.matches.map { [$0.0, $0.1] } == [[0, 1], [2, 1]])

        let file = try block.record(at: 2)
        #expect(file.slot == 2)
        #expect(file.plugin == UInt16(FLASH_PLUGIN_FILES))
        #expect(file.kind == 1)
        #expect(file.score == 0.25)
        #expect(file.title == "Şeker notları.txt")
        #expect(file.subtitle == "~/Documents")
        #expect(file.iconKey == "")
        #expect(file.accessory == "")
        #expect(file.matches.map { [$0.0, $0.1] } == [[0, 2]])

        #expect(throws: FlashError.self) { try block.record(at: 3) }
    }

    @Test func boundsAreCheckedOnEveryRead() throws {
        let core = try Core(dataDirectory: tempDirectory("bounds")) { _ in }
        let original = try core.testDummyResults().bytesForTesting()
        let (textOffset, file) = original.withUnsafeBytes { raw in
            (
                Int(UInt32(littleEndian: raw.loadUnaligned(fromByteOffset: 16, as: UInt32.self))),
                raw.loadUnaligned(fromByteOffset: 32 + 52 * 2, as: FlashResultRecord.self)
            )
        }
        func withView(total: Int, _ body: (ResultBlock) throws -> Void) throws {
            var bytes = original
            withUnsafeBytes(of: UInt32(total).littleEndian) { bytes.replaceSubrange(20..<24, with: $0) }
            try bytes.withUnsafeBytes { raw in try body(try ResultBlock(viewing: raw)) }
        }

        // Cut inside the last row's title: the title read itself must fail, not a later field.
        let titleStart = textOffset + Int(file.title.offset)
        try withView(total: titleStart + 1) { view in
            let error = #expect(throws: FlashError.self) { try view.record(at: 2) }
            #expect(error?.kind == .internal)
            #expect(error?.details.hasPrefix("text \(titleStart)..<") == true)
            let safari = try view.record(at: 0)
            #expect(safari.title == "Safari")
        }

        // One byte short only cuts the last row's match ranges, which must fail as well.
        let matchesStart = textOffset + Int(file.matches.offset)
        try withView(total: original.count - 1) { view in
            let error = #expect(throws: FlashError.self) { try view.record(at: 2) }
            #expect(error?.kind == .internal)
            #expect(error?.details.hasPrefix("text \(matchesStart)..<") == true)
        }
    }

    @MainActor
    @Test func eventsArriveOnTheMainActorFromACoreThread() async throws {
        let received = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: tempDirectory("events")) { event in
            MainActor.assertIsolated()
            #expect(Thread.isMainThread)
            if case .results(let block) = event {
                received.withLock { $0 = block }
            }
        }
        try core.testFireEvent()
        _ = try await waitUntil { received.withLock { $0 != nil } }
        let block = try #require(received.withLock { $0 })
        #expect(block.receivedOffMainThread)
        #expect(block.queryNo == 42)
        #expect(try block.record(at: 2).title == "Şeker notları.txt")
        received.withLock { $0 = nil }
    }
}

// Raw C callbacks below talk to CFlash directly so the checks happen at the C boundary, before any main-queue hop.

private let reentryResult = Atomic<Int>(0)

private let reenteringCallback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void = {
    _, kind, payload in
    // Only a RESULTS payload is owned; the index's start-up progress event is borrowed.
    guard kind == FLASH_EVENT_KIND_RESULTS.rawValue else { return }
    flash_results_free(UnsafeMutablePointer(mutating: payload?.assumingMemoryBound(to: FlashResultHeader.self)))
    var abi: UInt32 = 0
    let status = flash_version(&abi, nil)
    reentryResult.store(status == 0 && abi == 1 ? 1 : 2, ordering: .sequentiallyConsistent)
}

private let afterFreeCount = Atomic<Int>(0)

private let countingCallback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void = {
    _, kind, payload in
    // Counts the test events only; the index's start-up progress event is borrowed and not one of
    // them.
    guard kind == FLASH_EVENT_KIND_RESULTS.rawValue else { return }
    // Slow on purpose: free must wait for a callback already in flight.
    usleep(30_000)
    flash_results_free(UnsafeMutablePointer(mutating: payload?.assumingMemoryBound(to: FlashResultHeader.self)))
    afterFreeCount.add(1, ordering: .sequentiallyConsistent)
}

private func rawCore(
    _ name: String,
    _ callback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void
) throws -> OpaquePointer {
    var path = tempDirectory(name).path(percentEncoded: false)
    return try path.withUTF8 { dir in
        var config = FlashConfig()
        config.struct_size = UInt32(MemoryLayout<FlashConfig>.size)
        config.data_dir = FlashStr(ptr: dir.baseAddress, len: dir.count)
        config.callback = callback
        var core: OpaquePointer?
        let status = flash_core_new(&config, &core, nil)
        try #require(status == 0)
        return try #require(core)
    }
}

@Suite(.serialized) struct RawCallbackTests {
    @Test func callbackMayReenterTheCore() async throws {
        reentryResult.store(0, ordering: .sequentiallyConsistent)
        let core = try rawCore("reentry", reenteringCallback)
        defer { flash_core_free(core) }
        #expect(flash_test_fire_event(core, nil) == 0)
        _ = try await waitUntil { reentryResult.load(ordering: .sequentiallyConsistent) != 0 }
        #expect(reentryResult.load(ordering: .sequentiallyConsistent) == 1)
    }

    @Test func noCallbackAfterFreeReturns() throws {
        afterFreeCount.store(0, ordering: .sequentiallyConsistent)
        let core = try rawCore("after-free", countingCallback)
        #expect(flash_test_fire_event(core, nil) == 0)
        // flash_core_free joins the core threads before returning, so the slow callback must finish first.
        flash_core_free(core)
        #expect(afterFreeCount.load(ordering: .sequentiallyConsistent) == 1)
    }
}

@Suite(.serialized) struct LogTests {
    // The only test that calls Log.initialize: the log is process-wide and the first init wins.
    @Test func twoCoresShareOneLog() async throws {
        let root = tempDirectory("log")
        let logs = root.appending(path: "logs")
        try Log.initialize(directory: logs, level: .info)
        let markerA = "marker-A-\(UUID().uuidString)"
        let markerB = "marker-B-\(UUID().uuidString)"

        var a: Core? = try Core(dataDirectory: root.appending(path: "a")) { _ in }
        let b = try Core(dataDirectory: root.appending(path: "b")) { _ in }
        try Log.write(.info, markerA)
        #expect(a != nil)
        a = nil
        try Log.write(.info, markerB)
        try b.testFireEvent()

        let passed = try await waitUntil {
            let lines = self.readLogs(logs).split(separator: "\n")
            guard let a = lines.firstIndex(where: { $0.contains(markerA) }),
                let freed = lines[a...].firstIndex(where: { $0.contains("core freed") })
            else { return false }
            let after = lines[freed...]
            return after.contains { $0.contains(markerB) } && after.contains { $0.contains("test event fired") }
        }
        #expect(passed, "log was:\n\(readLogs(logs))")
    }

    private func readLogs(_ directory: URL) -> String {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false))) ?? []
        return names.filter { $0.hasPrefix("flash.") && $0.hasSuffix(".log") }.sorted()
            .compactMap { try? String(contentsOf: directory.appending(path: $0), encoding: .utf8) }
            .joined()
    }
}

private final class SeenEvents: Sendable {
    let count = Mutex(0)
}
