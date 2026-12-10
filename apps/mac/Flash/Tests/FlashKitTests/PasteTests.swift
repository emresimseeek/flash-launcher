import AppKit
import Carbon.HIToolbox
import Testing

@testable import FlashKit

/// A keyboard layout as two tables: what each key types plain and under Command.
@MainActor
final class TableTranslator: LayoutTranslator {
    let table: [UInt16: String]
    let command: [UInt16: String]
    private(set) var calledOffMain = false

    /// A layout that types the same with and without Command.
    init(_ table: [UInt16: String]) {
        self.table = table
        self.command = table
    }

    init(plain: [UInt16: String], command: [UInt16: String]) {
        self.table = plain
        self.command = command
    }

    func characters(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> String? {
        if !Thread.isMainThread { calledOffMain = true }
        return modifiers.contains(.command) ? command[keyCode] : table[keyCode]
    }

    static var abc: TableTranslator {
        TableTranslator([UInt16(kVK_ANSI_V): "v", UInt16(kVK_ANSI_Q): "q", UInt16(kVK_ANSI_Z): "z"])
    }

    /// Turkish-F: v sits where QWERTY has the period's neighbour, q where QWERTY has x.
    static var turkishF: TableTranslator {
        TableTranslator([UInt16(kVK_ANSI_Period): "v", UInt16(kVK_ANSI_X): "q", UInt16(kVK_ANSI_V): "c"])
    }

    /// "Dvorak - QWERTY ⌘": Dvorak while typing (v on the QWERTY period key, q on x), QWERTY while
    /// Command is held.
    static var dvorakQwertyCommand: TableTranslator {
        TableTranslator(
            plain: [UInt16(kVK_ANSI_Period): "v", UInt16(kVK_ANSI_X): "q"],
            command: [UInt16(kVK_ANSI_V): "v", UInt16(kVK_ANSI_Q): "q"])
    }

    static var none: TableTranslator { TableTranslator([:]) }
}

/// A paster over fakes, with a clock the tests move.
@MainActor
final class PasteFixture {
    let pasteboard = FakePasteboard()
    let poster = FakePoster()
    let access: FakeAccess
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let gate: PostEventGate
    let paster: EventPaster

    init(
        granted: Bool = true,
        layout: KeyLayout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
    ) {
        access = FakeAccess(granted: granted)
        gate = PostEventGate(access: access)
        paster = EventPaster(
            services: PasteServices(
                pasteboard: pasteboard, poster: poster, layout: layout, gate: gate, scheduler: scheduler, probe: nil,
                log: log))
        let scheduler = self.scheduler
        poster.clock = { scheduler.now }
    }
}

@MainActor
@Suite struct PasteTests {
    @Test func pasteWithoutAccessRequestsOncePerLaunchAndDoesNotPaste() {
        let f = PasteFixture(granted: false)
        #expect(f.paster.paste("hello", restore: true) == .needsAccess)
        #expect(f.paster.paste("again", restore: true) == .needsAccess)
        #expect(f.access.requests == 1, "one prompt per launch")
        #expect(f.pasteboard.writes.isEmpty)
        #expect(f.poster.posted.isEmpty)
    }

    @Test func pasteWithAccessWritesPostsAndRestores() {
        let f = PasteFixture()
        f.poster.heldUntil = .zero
        #expect(f.paster.paste("hello", restore: true) == .started)
        #expect(f.pasteboard.reads == 1, "saved first")
        #expect(f.pasteboard.writes.map(\.text) == ["hello"])
        #expect(f.poster.posted.map(\.key.keyDown) == [true, false])
        #expect(f.poster.posted.allSatisfy { $0.key.flags == .maskCommand && $0.key.keyCode == UInt16(kVK_ANSI_V) })
        #expect(f.poster.posted.allSatisfy { $0.key.tap == .cgSessionEventTap })
        #expect(f.pasteboard.restored.isEmpty)
        f.scheduler.advance(by: .milliseconds(299))
        #expect(f.pasteboard.restored.isEmpty)
        f.scheduler.advance(by: .milliseconds(1))
        #expect(f.pasteboard.restored.count == 1)
        #expect(f.pasteboard.restored[0].first?.entries.first?.data == Data("old".utf8))
    }

    @Test func restoreSkippedWhenTheClipboardChangedMeanwhile() {
        let f = PasteFixture()
        f.paster.paste("hello", restore: true)
        f.pasteboard.changeCount += 1
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.isEmpty)
    }

    @Test func ownWriteCarriesTransientAndOwnMarkers() {
        let f = PasteFixture()
        f.paster.paste("hello", restore: false)
        #expect(f.pasteboard.writes.first?.markers == [ClipMarkers.transient, ClipMarkers.own])
        #expect(ClipMarkers.transient == "org.nspasteboard.TransientType")
    }

    @Test func postedEventsCarryTheUserDataTag() {
        let f = PasteFixture()
        f.paster.paste("hello", restore: false)
        #expect(f.poster.posted.count == 2)
        #expect(f.poster.posted.allSatisfy { $0.key.userData == OwnEventTag.userData })
    }

    @Test func snapshotKeepsKnownTypesAndMarkersOnly() throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        board.clearContents()
        let item = NSPasteboardItem()
        item.setString("secret", forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
        item.setData(Data(), forType: NSPasteboard.PasteboardType("com.agilebits.onepassword"))
        item.setData(Data("x".utf8), forType: NSPasteboard.PasteboardType("com.example.private-format"))
        board.writeObjects([item])
        let saved = try #require(SystemPasteboard(pasteboard: board).items(keeping: snapshotKeeps, limit: 1 << 20))
        let types = Set(saved.flatMap { $0.entries.map(\.type) })
        #expect(types.contains(NSPasteboard.PasteboardType.string.rawValue))
        #expect(types.contains("org.nspasteboard.ConcealedType"), "a secret comes back with its marker")
        #expect(types.contains("com.agilebits.onepassword"))
        #expect(!types.contains("com.example.private-format"))
    }

    @Test func snapshotOverFiftyMiBIsNotTaken() {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        board.clearContents()
        board.setData(Data(count: EventPaster.snapshotLimit + 1), forType: .tiff)
        #expect(
            SystemPasteboard(pasteboard: board).items(keeping: snapshotKeeps, limit: EventPaster.snapshotLimit) == nil)
        let f = PasteFixture()
        f.pasteboard.isTooLarge = true
        f.paster.paste("hello", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.isEmpty)
        #expect(f.log.count { $0.contains("50 MiB") } == 1)
    }

    @Test func askOrDenyBehaviorSkipsSaveAndRestore() {
        for behavior in [1, 3] {
            let f = PasteFixture()
            f.pasteboard.accessBehavior = behavior
            f.paster.paste("hello", restore: true)
            f.scheduler.advance(by: .milliseconds(300))
            #expect(f.pasteboard.reads == 0, "no read that could raise the alert")
            #expect(f.pasteboard.restored.isEmpty)
            #expect(f.pasteboard.writes.count == 1, "the text is still pasted")
        }
    }

    @Test func defaultBehaviorSkipsSaveAndRestore() {
        let f = PasteFixture()
        // `.default` is "ask upon programmatic access" for the general pasteboard.
        f.pasteboard.accessBehavior = 0
        f.paster.paste("hello", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.reads == 0)
        #expect(f.pasteboard.restored.isEmpty)
        #expect(f.log.count { $0.contains("behaviour 0") } == 1)
    }

    @Test func commandVKeyIsFoundOnABC() {
        // The real layout of the machine the gate runs on (ABC, checked by the real-app preflight).
        #expect(KeyLayout().pasteKey() == UInt16(kVK_ANSI_V))
        #expect(KeyLayout().lockKey() == UInt16(kVK_ANSI_Q))
    }

    @Test func layoutKeysForInjectedLayouts() {
        let abc = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        #expect(abc.pasteKey() == 0x09 && abc.lockKey() == 0x0C)
        let turkish = KeyLayout(primary: TableTranslator.turkishF, fallback: TableTranslator.none)
        #expect(turkish.pasteKey() == UInt16(kVK_ANSI_Period))
        #expect(turkish.lockKey() == UInt16(kVK_ANSI_X))
        let dvorak = KeyLayout(primary: TableTranslator.dvorakQwertyCommand, fallback: TableTranslator.none)
        #expect(dvorak.pasteKey() == 0x09, "Command switches the layout to QWERTY")
        #expect(dvorak.lockKey() == 0x0C)
        #expect(UnicodeLayoutTranslator.modifierKeyState(KeyLayout.shortcutModifiers) == 1, "cmdKey >> 8")
    }

    @Test func layoutFinderFallsBackToUCKeyTranslateThenANSI() {
        let fallback = KeyLayout(primary: TableTranslator.none, fallback: TableTranslator.turkishF)
        #expect(fallback.pasteKey() == UInt16(kVK_ANSI_Period))
        let neither = KeyLayout(primary: TableTranslator.none, fallback: TableTranslator.none)
        #expect(neither.pasteKey() == UInt16(kVK_ANSI_V))
        #expect(neither.lockKey() == UInt16(kVK_ANSI_Q))
        // The real fallback reads the current layout under Command.
        #expect(
            UnicodeLayoutTranslator().characters(keyCode: UInt16(kVK_ANSI_V), modifiers: .command)?.lowercased() == "v")
    }

    @Test func heldModifiersAreAwaitedThenPostedWithExplicitFlags() {
        let f = PasteFixture()
        f.poster.heldUntil = .milliseconds(40)
        f.paster.paste("hello", restore: false)
        #expect(f.poster.posted.isEmpty)
        for _ in 0..<4 { f.scheduler.advance(by: .milliseconds(10)) }
        #expect(f.poster.posted.map(\.at) == [.milliseconds(40), .milliseconds(40)])
        let g = PasteFixture()
        g.poster.heldUntil = .milliseconds(300)
        g.paster.paste("hello", restore: false)
        for _ in 0..<30 { g.scheduler.advance(by: .milliseconds(10)) }
        #expect(g.poster.posted.map(\.at) == [.milliseconds(250), .milliseconds(250)])
        #expect((f.poster.posted + g.poster.posted).allSatisfy { $0.key.flags == .maskCommand })
    }

    @Test func twoPastesBeforeTheFirstIsPostedRestoreTheUsersClipboard() {
        let f = PasteFixture()
        f.poster.heldUntil = .milliseconds(100)
        f.paster.paste("one", restore: true)
        for _ in 0..<3 { f.scheduler.advance(by: .milliseconds(10)) }
        f.paster.paste("two", restore: true)
        #expect(f.pasteboard.reads == 1, "the clipboard holding Flash's own text is never saved")
        for _ in 0..<200 { f.scheduler.advance(by: .milliseconds(10)) }
        #expect(f.pasteboard.restored.count == 1, "one restore, after the last paste")
        #expect(f.pasteboard.restored.first?.first?.entries.first?.data == Data("old".utf8))
    }

    @Test func aSecondPasteAfterThePostCarriesTheFirstSnapshot() {
        let f = PasteFixture()
        f.paster.paste("one", restore: true)
        f.scheduler.advance(by: .milliseconds(100))
        f.paster.paste("two", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.last?.first?.entries.first?.data == Data("old".utf8))
    }

    @Test func aCopyBetweenTwoPastesIsWhatTheSecondRestores() {
        let f = PasteFixture()
        f.paster.paste("one", restore: true)
        f.scheduler.advance(by: .milliseconds(100))
        // The user copied something new: that is now the clipboard to give back.
        f.pasteboard.changeCount += 1
        f.pasteboard.items = [SavedItem(entries: [("public.utf8-plain-text", Data("mine".utf8))])]
        f.paster.paste("two", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.count == 1)
        #expect(f.pasteboard.restored.first?.first?.entries.first?.data == Data("mine".utf8))
    }

    @Test func keyLayoutRunsOnTheMainActor() {
        let table = TableTranslator.abc
        _ = KeyLayout(primary: table, fallback: TableTranslator.none).pasteKey()
        #expect(!table.calledOffMain)
        MainActor.assertIsolated()
    }

    @Test func lockWithoutAccessFollowsThePasteFlow() async {
        let access = FakeAccess(granted: false)
        let gate = PostEventGate(access: access)
        let poster = FakePoster()
        let runner = LiveSystemRunner(
            platform: FakePlatform(), gate: gate,
            lockKeys: LockKeyServices(
                poster: poster, layout: KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none),
                scheduler: ManualScheduler()),
            log: RecordingLogSink())
        var status: SystemCommandOutcome?
        runner.run("lock") { status = $0 }
        #expect(status == .failed(PostEventGate.missingText))
        runner.run("lock") { _ in }
        #expect(access.requests == 1, "the paste and the lock share one prompt per launch")
        #expect(poster.posted.isEmpty)
    }

    @Test func noCopyFallbackWhenAccessIsMissing() {
        let f = PasteFixture(granted: false)
        f.paster.paste("hello", restore: true)
        #expect(f.pasteboard.writes.isEmpty)
        #expect(f.pasteboard.copies.isEmpty)
    }
}
