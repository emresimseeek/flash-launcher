import AppKit
import FlashCore
import Foundation
import Security
import Testing

@testable import FlashKit

@MainActor
private final class RecordingPasteboardSink: PasteboardWriteSink {
    enum Op: Equatable {
        case prepare(NSPasteboard.ContentsOptions)
        case clear
        case writeObjects(itemTypes: [[String]], strings: [String?])
        case setString(String, String)
    }

    var changeCount = 0
    var ops: [Op] = []

    func prepareForNewContents(with options: NSPasteboard.ContentsOptions) -> Int {
        changeCount += 1
        ops.append(.prepare(options))
        return changeCount
    }

    func clearContents() -> Int {
        changeCount += 1
        ops.append(.clear)
        return changeCount
    }

    func writeObjects(_ objects: [any NSPasteboardWriting]) -> Bool {
        let items = objects.compactMap { $0 as? NSPasteboardItem }
        let types = items.map { $0.types.map(\.rawValue) }
        let strings = items.map { $0.string(forType: .string) }
        ops.append(.writeObjects(itemTypes: types, strings: strings))
        return true
    }

    func setString(_ string: String, forType dataType: NSPasteboard.PasteboardType) -> Bool {
        ops.append(.setString(string, dataType.rawValue))
        return true
    }
}

@MainActor
final class FakeWallTimer: WallClockTimer {
    var cancelled = false
    let seconds: Int
    let handler: @MainActor () -> Void

    init(seconds: Int, handler: @escaping @MainActor () -> Void) {
        self.seconds = seconds
        self.handler = handler
    }

    func cancel() { cancelled = true }
    func fire() {
        guard !cancelled else { return }
        handler()
    }
}

@MainActor
final class FakeWallTimerFactory: WallClockTimerFactory {
    var timers: [FakeWallTimer] = []

    func schedule(afterSeconds seconds: Int, handler: @escaping @MainActor () -> Void) -> any WallClockTimer {
        let timer = FakeWallTimer(seconds: seconds, handler: handler)
        timers.append(timer)
        return timer
    }
}

@MainActor
private final class FakeSampler: ColorSampling {
    var callCount = 0
    var nextColor: NSColor?
    var pendingDone: (@MainActor (NSColor?) -> Void)?
    var completeImmediately = true

    func sample(done: @escaping @MainActor (NSColor?) -> Void) {
        callCount += 1
        if completeImmediately {
            done(nextColor)
        } else {
            pendingDone = done
        }
    }
}

@MainActor
final class DevToolsFakePasteboard: PasteboardAccess {
    var accessBehavior = PasteboardBehavior.alwaysAllow
    var changeCount = 0
    var clearCalls = 0
    var concealedCopies: [String] = []
    var plainCopies: [String] = []
    var savedItems: [SavedItem] = []

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? { savedItems }

    func write(_ text: String, markers: [String]) -> Int {
        changeCount += 1
        return changeCount
    }

    @discardableResult
    func restore(_ items: [SavedItem]) -> Int {
        changeCount += 1
        savedItems = items
        return changeCount
    }

    func copy(_ text: String) {
        changeCount += 1
        plainCopies.append(text)
    }

    func copyConcealed(_ text: String) -> Int {
        changeCount += 1
        concealedCopies.append(text)
        savedItems = [
            SavedItem(entries: [
                (NSPasteboard.PasteboardType.string.rawValue, Data(text.utf8)),
                (ClipMarkers.concealed, Data()),
                (ClipMarkers.own, Data()),
            ])
        ]
        return changeCount
    }

    @discardableResult
    func clearContents() -> Int {
        changeCount += 1
        clearCalls += 1
        return changeCount
    }

    func writeClip(_ clip: ClipPayload) -> Int? { nil }
}

@MainActor
@Suite("DevTools")
struct DevToolsTests {
    @Test func copyConcealedAndTempPasteStayOnThisMac() {
        let sink = RecordingPasteboardSink()
        let pb = SystemPasteboard(sink: sink)

        _ = pb.copyConcealed("s3cr3t!")
        #expect(sink.ops.count == 2)
        #expect(sink.ops[0] == .prepare(.currentHostOnly))
        if case .writeObjects(let types, let strings) = sink.ops[1] {
            #expect(strings == ["s3cr3t!"])
            #expect(types.first?.contains(ClipMarkers.concealed) == true)
            #expect(types.first?.contains(ClipMarkers.own) == true)
        } else {
            Issue.record("expected writeObjects")
        }

        sink.ops.removeAll()
        _ = pb.write("temp", markers: [ClipMarkers.transient, ClipMarkers.own])
        #expect(sink.ops.first == .prepare(.currentHostOnly))

        sink.ops.removeAll()
        _ = pb.restore([SavedItem(entries: [(ClipMarkers.concealed, Data())])])
        #expect(sink.ops.first == .prepare(.currentHostOnly))

        sink.ops.removeAll()
        _ = pb.restore([SavedItem(entries: [(NSPasteboard.PasteboardType.string.rawValue, Data("hi".utf8))])])
        #expect(sink.ops.first == .clear)

        sink.ops.removeAll()
        pb.copy("normal")
        #expect(sink.ops.first == .clear)
    }

    @Test func secretClearerFollowsOwnershipAndRestores() {
        let pb = DevToolsFakePasteboard()
        let factory = FakeWallTimerFactory()
        let log = RecordingLogSink()
        var remembered: [Int] = []
        let clearer = SecretClipboardClearer(
            pasteboard: pb,
            timerFactory: factory,
            rememberOwnWrite: { remembered.append($0) },
            log: log)

        #expect(!clearer.hasActiveTimer)

        // Arm on concealed copy; fire clears because changeCount still matches.
        let count1 = pb.copyConcealed("pw-1")
        clearer.arm(changeCount: count1)
        #expect(clearer.hasActiveTimer)
        #expect(factory.timers.last?.seconds == secretClearSeconds)
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 1)
        #expect(remembered == [pb.changeCount])
        #expect(!clearer.hasActiveTimer)

        // User copies something else before deadline: clear skips.
        let count2 = pb.copyConcealed("pw-2")
        clearer.arm(changeCount: count2)
        pb.copy("user text")
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 1)

        // Second password copy replaces the first timer.
        let count3 = pb.copyConcealed("pw-3")
        clearer.arm(changeCount: count3)
        let firstTimer = factory.timers.last!
        let count4 = pb.copyConcealed("pw-4")
        clearer.arm(changeCount: count4)
        #expect(firstTimer.cancelled)
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 2)

        // Restored password keeps its clear across a temporary paste.
        let count5 = pb.copyConcealed("pw-5")
        clearer.arm(changeCount: count5)
        let restoredCount = pb.restore(pb.savedItems)
        clearer.noteRestored(from: count5, to: restoredCount)
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 3)

        // Quit clears only our copy.
        let count6 = pb.copyConcealed("pw-6")
        clearer.arm(changeCount: count6)
        clearer.clearOnQuit()
        #expect(pb.clearCalls == 4)
        clearer.clearOnQuit()
        #expect(pb.clearCalls == 4)
    }

    @Test func overlappingPreparedPastePreservesConcealedClear() {
        let pb = DevToolsFakePasteboard()
        let scheduler = ManualScheduler()
        let factory = FakeWallTimerFactory()
        let log = RecordingLogSink()
        let guardState = PasteboardGuard(pasteboard: pb)
        let clearer = SecretClipboardClearer(
            pasteboard: pb,
            timerFactory: factory,
            rememberOwnWrite: { guardState.remember($0) },
            log: log)
        guardState.onRestored = { [weak clearer] old, new in
            clearer?.noteRestored(from: old, to: new)
        }
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let paster = EventPaster(
            services: PasteServices(
                pasteboard: pb,
                poster: FakePoster(),
                layout: layout,
                gate: gate,
                scheduler: scheduler,
                probe: nil,
                log: log),
            guardState: guardState)

        // User copies a concealed password; clearer arms on its changeCount.
        let secretCount = pb.copyConcealed("pw-overlap")
        clearer.arm(changeCount: secretCount)

        // First temporary paste starts; its restore is still pending.
        #expect(paster.paste("first", restore: true) == .started)

        // Second paste prepares while the first is in flight (snippet expansion path), then runs.
        #expect(paster.prepareTemporaryPaste())
        #expect(paster.paste("second", restore: true) == .started)

        // Restore finishes, handing back the original concealed password at a new changeCount.
        scheduler.advance(by: EventPaster.restoreDelay)
        #expect(pb.clearCalls == 0)

        // Deadline fires: clearer tracked the restore across the overlapping prepared paste and clears.
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 1)
    }

    @Test func colorPickerFlowAndComponentRounding() {
        var events: [String] = []
        var pickedRGBAs: [UInt32] = []
        var performed: [FlashAction] = []
        let sampler = FakeSampler()
        let coordinator = ColorPickerCoordinator(
            sampler: sampler,
            hidePanel: { events.append("hide") },
            colorPicked: { rgba in
                pickedRGBAs.append(rgba)
                return .copyText("#3b82f6")
            },
            performAction: { performed.append($0) },
            log: RecordingLogSink(),
            scheduleNextTurn: { work in
                events.append("nextTurn")
                work()
            })

        // Nil pick copies nothing.
        sampler.nextColor = nil
        coordinator.pick()
        #expect(events == ["hide", "nextTurn"])
        #expect(pickedRGBAs.isEmpty)
        #expect(performed.isEmpty)

        // Valid pick hides panel first, converts to sRGB, calls core, performs CopyText.
        sampler.nextColor = NSColor(srgbRed: 59.0 / 255.0, green: 130.0 / 255.0, blue: 246.0 / 255.0, alpha: 1.0)
        coordinator.pick()
        #expect(pickedRGBAs == [0x3B82_F6FF])
        #expect(performed == [.copyText("#3b82f6")])

        // Second pick while sampling is dropped.
        sampler.completeImmediately = false
        coordinator.pick()
        coordinator.pick()
        #expect(coordinator.droppedCount == 1)
        sampler.pendingDone?(nil)
        #expect(!coordinator.isSampling)

        // Clamping and half-up rounding.
        let outOfRange = NSColor(srgbRed: -0.02, green: 1.03, blue: 0.5 / 255.0, alpha: 1.0)
        #expect(FlashColor.packSRGB(outOfRange) == 0x00FF_01FF)

        // Pattern color cannot convert to sRGB -> nil.
        let pattern = NSColor(patternImage: NSImage(size: NSSize(width: 1, height: 1)))
        #expect(FlashColor.packSRGB(pattern) == nil)
    }

    @Test func swatchKeyLabelsAndSymbols() {
        #expect(parseColorSwatchKey("color:ff8800ff") == 0xFF88_00FF)
        #expect(parseColorSwatchKey("color:3b82f680") == 0x3B82_F680)
        #expect(parseColorSwatchKey("color:bad") == nil)
        #expect(parseColorSwatchKey("other:ff8800ff") == nil)

        #expect(kindLabel(for: ResultRow.colorKind) == "Color")
        #expect(kindLabel(for: ResultRow.generatorKind) == "Generator")

        for key in [
            "dev.uuid", "dev.uuid_v7", "color.pick",
            "devtools.random", "devtools.coin", "devtools.dice", "devtools.password",
        ] {
            let symbolName = CommandSymbols.symbol(forIconKey: key)
            #expect(symbolName != CommandSymbols.fallbackSymbol, "missing symbol for \(key)")
            #expect(
                NSImage(systemSymbolName: symbolName, accessibilityDescription: nil) != nil,
                "symbol \(symbolName) for \(key) does not resolve on this macOS")
        }
    }

    @Test func randomKeyFailureAndZeroing() {
        let failed = generateRandomKey(provider: { _, _ in errSecUnimplemented })
        if case .failure(let status) = failed {
            #expect(status == errSecUnimplemented)
        } else {
            Issue.record("expected failure")
        }

        let succeeded = generateRandomKey()
        guard case .success(var key) = succeeded else {
            Issue.record("expected success")
            return
        }
        #expect(key.count == randomKeyLength)
        #expect(key.contains(where: { $0 != 0 }))
        zeroBuffer(&key)
        #expect(key.allSatisfy { $0 == 0 })
    }

    @Test func passwordSettingsWriteTheCore() {
        let core = FakeCore()
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        model.setPasswordLength(32)
        model.setPasswordSymbols(false)
        #expect(core.state.withLock { $0.settings["devtools.password_length"] } == "32")
        #expect(core.state.withLock { $0.settings["devtools.password_symbols"] } == "false")
        model.detach()
    }
}
