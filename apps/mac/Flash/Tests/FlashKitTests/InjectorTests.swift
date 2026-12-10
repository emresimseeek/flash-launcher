import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// The main-thread half of a paste expansion, recorded.
@MainActor
final class FakeExpansionPaster: ExpansionPasting {
    var prepareAnswer = true
    /// The post grant as main reads it, apart from the key lane's copy.
    var postAllowed = true
    private(set) var calls: [String] = []

    func allowPost() -> Bool { postAllowed }

    func prepareTemporaryPaste() -> Bool {
        calls.append("prepare")
        return prepareAnswer
    }

    func paste(_ text: String, restore: Bool) -> PasteOutcome {
        calls.append("paste \(text.unicodeScalars.count) restore=\(restore)")
        return .started
    }

    func pasteKeyCode() -> UInt16 { 0x2F }
}

/// A performer whose jobs run inline, with granted facts unless a test changes them.
final class PerformerFixture: @unchecked Sendable {
    let lane = KeyLane()
    let poster = RecordingPoster()
    let reports = Mutex<[ExpansionReport]>([])
    let mainWork = Mutex<[@MainActor @Sendable () -> Void]>([])
    nonisolated(unsafe) var paster: FakeExpansionPaster?
    lazy var performer = ExpansionPerformer(
        lane: lane, injector: KeyInjector(poster: poster, lane: lane, sleep: { _ in }),
        dispatch: ExpansionDispatch(
            enqueue: { $0() },
            onMain: { [self] work in mainWork.withLock { $0.append(work) } },
            pasting: { [self] in paster },
            report: { [self] report in reports.withLock { $0.append(report) } }))

    init() {
        lane.canPostNow.store(true, ordering: .relaxed)
        lane.canListenNow.store(true, ordering: .relaxed)
    }

    func submit(_ text: String, erase: Int = 4, mode: ExpandMode = .type) {
        let token = lane.markPending()
        performer.submit(ExpansionRequest(erase: erase, text: text, mode: mode, seenAt: 1, token: token))
    }

    @MainActor
    func runMain() {
        let work = mainWork.withLock { list -> [@MainActor @Sendable () -> Void] in
            defer { list.removeAll() }
            return list
        }
        for item in work { item() }
    }

    var last: ExpansionReport? { reports.withLock { $0.last } }
}

@Suite struct InjectorTests {
    @Test func expandTypePostsEraseThenScalarsInOrder() {
        let f = PerformerFixture()
        f.submit("hé😀", erase: 2)
        let posted = f.poster.posted
        let delete = UInt16(kVK_Delete)
        #expect(posted.prefix(4).map(\.key) == [delete, delete, delete, delete])
        #expect(posted.prefix(4).map(\.down) == [true, false, true, false])
        #expect(posted.prefix(4).allSatisfy { $0.unicode == nil })
        let text = Array(posted.dropFirst(4))
        #expect(text.count == 6)
        #expect(text.map(\.down) == [true, false, true, false, true, false])
        #expect(text[0].unicode == Array("h".utf16) && text[1].unicode == Array("h".utf16))
        #expect(text[2].unicode == Array("é".utf16))
        #expect(text[4].unicode == Array("😀".utf16), "a surrogate pair goes out as one event")
        #expect(f.last?.mode == .type && f.last?.wasAborted == false)
    }

    @Test func typeEventsCarryNoFlagsAndTheTag() {
        let f = PerformerFixture()
        f.submit("ab")
        #expect(f.poster.posted.allSatisfy { $0.flags.isEmpty })
        #expect(OwnEventTag.userData == 0x666C_6173_6801, "the injector's source carries the one shared tag")
    }

    @Test func typeChunkIsOneScalar() {
        let f = PerformerFixture()
        f.submit("abc", erase: 0)
        #expect(
            f.poster.posted.compactMap(\.unicode).allSatisfy {
                String(decoding: $0, as: UTF16.self).unicodeScalars.count == 1
            })
    }

    @MainActor
    @Test func expandPasteErasesThenPastesAndRestores() {
        let f = PerformerFixture()
        let paster = FakeExpansionPaster()
        f.paster = paster
        f.submit("line one\nline two", erase: 4, mode: .paste)
        #expect(f.poster.posted.isEmpty, "nothing happens before the main-thread block")
        f.runMain()
        #expect(paster.calls == ["prepare", "paste 17 restore=true"])
        #expect(f.poster.posted.count == 8, "four backspaces, down and up")
        #expect(f.last?.mode == .paste && f.last?.pasteKey == 0x2F)
    }

    @MainActor
    @Test func pasteModeKeepsTheKeywordWhenTheClipboardCannotBeRestored() {
        let f = PerformerFixture()
        let paster = FakeExpansionPaster()
        paster.prepareAnswer = false
        f.paster = paster
        f.submit("long", mode: .paste)
        f.runMain()
        #expect(f.poster.posted.isEmpty, "nothing erased: the keyword stays")
        #expect(paster.calls == ["prepare"])
        #expect(f.last?.refused == .clipboard)
    }

    @MainActor
    @Test func pasteModeRevokedAfterTheLaneCheckErasesNothing() {
        let f = PerformerFixture()
        let paster = FakeExpansionPaster()
        // The lane still says granted: main's own check is the one that sees the revoke.
        paster.postAllowed = false
        f.paster = paster
        f.submit("long", mode: .paste)
        f.runMain()
        #expect(f.poster.posted.isEmpty, "nothing erased: the keyword stays")
        #expect(paster.calls.isEmpty, "no save is made for a paste that cannot run")
        #expect(f.last?.refused == .permission)
    }

    @Test func secondExpansionWaitsForTheFirst() {
        let queue = DispatchQueue(label: "test.inject")
        let lane = KeyLane()
        lane.canPostNow.store(true, ordering: .relaxed)
        lane.canListenNow.store(true, ordering: .relaxed)
        let poster = RecordingPoster()
        let done = DispatchSemaphore(value: 0)
        let performer = ExpansionPerformer(
            lane: lane, injector: KeyInjector(poster: poster, lane: lane, sleep: { _ in }),
            dispatch: ExpansionDispatch(
                enqueue: { work in queue.async(execute: work) }, pasting: { nil }, report: { _ in done.signal() }))
        let first = lane.markPending()
        performer.submit(ExpansionRequest(erase: 0, text: "aa", mode: .type, seenAt: 0, token: first))
        done.wait()
        let second = lane.markPending()
        performer.submit(ExpansionRequest(erase: 0, text: "bb", mode: .type, seenAt: 0, token: second))
        done.wait()
        let texts = poster.posted.compactMap(\.unicode).map { String(decoding: $0, as: UTF16.self) }
        #expect(texts == ["a", "a", "a", "a", "b", "b", "b", "b"])
    }

    @Test func secureInputDropsTheExpansion() {
        let f = PerformerFixture()
        f.lane.isSecureInputOn.store(true, ordering: .relaxed)
        f.submit("text")
        #expect(f.poster.posted.isEmpty)
        #expect(f.last?.refused == .secureInput)
    }

    @Test func revokedBeforeInjectionDropsIt() {
        let f = PerformerFixture()
        f.lane.canPostNow.store(false, ordering: .relaxed)
        f.submit("text")
        #expect(f.poster.posted.isEmpty)
        #expect(f.last?.refused == .permission)
    }

    @Test func suppressionFilterIsSetOnTheSource() {
        let f = PerformerFixture()
        f.submit("ab")
        #expect(f.poster.suppression.first == 0.25, "the first run uses the header's default")
        f.submit("cd")
        let second = f.poster.suppression.last ?? 1
        #expect(second <= 0.25)
        #expect(second >= 0.02, "the measured run plus the 20 ms margin")
        let interval = SuppressionInterval()
        interval.record(500_000_000, for: .type)
        #expect(interval.seconds(for: .type) == 0.25, "never above the default")
        interval.record(10_000_000, for: .paste)
        #expect(abs(interval.seconds(for: .paste) - 0.03) < 0.000_001)
    }

    @Test func foreignEventCancelsBeforeTheFirstPost() {
        let f = PerformerFixture()
        let token = f.lane.markPending()
        _ = f.lane.cancelPending()
        f.performer.submit(ExpansionRequest(erase: 4, text: "never", mode: .type, seenAt: 0, token: token))
        #expect(f.poster.posted.isEmpty)
        #expect(f.last?.refused == .cancelled)
    }

    @Test func typeRunAbortsOnMouseDownOrActivation() {
        let f = PerformerFixture()
        let lane = f.lane
        f.poster.beforePost = { index in
            // A click arrives while the second letter goes out: that pair ends, nothing after it.
            if index == 7 { lane.bumpOther(abort: true) }
        }
        f.submit("abcdef", erase: 2)
        #expect(f.last?.wasAborted == true)
        let typed = f.poster.posted.compactMap(\.unicode).count
        #expect(typed == 4, "two letters, down and up; nothing more, nothing erased back")
    }

    @Test func longSnippetOver2000ScalarsAlwaysPastes() {
        let long = String(repeating: "x", count: 2001)
        #expect(
            ExpansionPerformer.mode(for: ExpansionRequest(erase: 4, text: long, mode: .type, seenAt: 0, token: 1))
                == .paste)
        let edge = String(repeating: "x", count: 2000)
        #expect(
            ExpansionPerformer.mode(for: ExpansionRequest(erase: 4, text: edge, mode: .type, seenAt: 0, token: 1))
                == .type)
    }

    @Test func heldModifiersAreWaitedForUpTo250ms() {
        let lane = KeyLane()
        let poster = RecordingPoster()
        poster.heldPolls = 3
        let slept = Mutex<[Duration]>([])
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { step in slept.withLock { $0.append(step) } })
        injector.waitForModifiers()
        #expect(slept.withLock { $0 } == [.milliseconds(5), .milliseconds(5), .milliseconds(5)])
        poster.heldPolls = 1000
        slept.withLock { $0.removeAll() }
        injector.waitForModifiers()
        #expect(slept.withLock { $0.count } == 50, "250 ms in 5 ms steps, then it posts anyway")
    }

    @MainActor
    @Test func quitDropsUnstartedInjectionsWithoutWaiting() {
        let f = PerformerFixture()
        f.lane.isQuitting.store(true, ordering: .relaxed)
        f.submit("typed")
        #expect(f.last?.refused == .quitting)
        f.lane.isQuitting.store(false, ordering: .relaxed)
        let paster = FakeExpansionPaster()
        f.paster = paster
        f.submit("pasted", mode: .paste)
        f.lane.isQuitting.store(true, ordering: .relaxed)
        f.runMain()
        #expect(paster.calls.isEmpty, "the main block checks quitting first and does nothing")
        #expect(f.poster.posted.isEmpty)
    }

    @MainActor
    @Test func expansionTimingLineHasNoText() throws {
        let f = PerformerFixture()
        f.submit("flash-ui-test-secret-text")
        let report = try #require(f.last)
        let line = WatcherHub.expandLine(report, lane: f.lane)
        #expect(line.hasPrefix("expand mode=type erase=4 scalars=25 "))
        #expect(!line.contains("secret") && !line.contains("flash-ui"))
    }
}
