import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// The core's key call, recorded: the keys, the threads they came from, and a scripted answer when
/// the characters typed so far end with a keyword.
final class RecordingSink: KeySink {
    private let state = Mutex<(keys: [String], threads: Set<String>, answers: [String: KeyDecision])>(([], [], [:]))

    func answer(_ keyword: String, with decision: KeyDecision) {
        state.withLock { $0.answers[keyword] = decision }
    }

    func keyTyped(_ key: KeyEvent) -> KeyDecision {
        let thread = Thread.isMainThread ? "main" : (Thread.current.name ?? "unnamed")
        return state.withLock { state in
            state.threads.insert(thread)
            switch key {
            case .character(let scalar): state.keys.append(String(scalar))
            case .backspace: state.keys.append("⌫")
            case .enter: state.keys.append("⏎")
            case .other: state.keys.append("OTHER")
            }
            guard case .character = key else { return .none }
            var word = ""
            for typed in state.keys.reversed() {
                guard typed.count == 1, typed != "⌫", typed != "⏎" else { break }
                word = typed + word
            }
            return state.answers.first { word.hasSuffix($0.key) }?.value ?? .none
        }
    }

    var keys: [String] { state.withLock { $0.keys } }
    var threads: Set<String> { state.withLock { $0.threads } }
}

/// A pipeline over a recording sink, with the expansions and notices it hands on.
final class PipelineFixture: @unchecked Sendable {
    let lane = KeyLane()
    let sink = RecordingSink()
    let expansions = Mutex<[ExpansionRequest]>([])
    let notices = Mutex<[KeyThreadNotice]>([])
    let ownPID: Int64 = 777
    lazy var pipeline = KeyPipeline(
        lane: lane, sink: sink, filter: OwnEventFilter(ownPID: ownPID), clock: { 42 },
        outputs: KeyPipelineOutputs(
            onExpand: { [self] request in expansions.withLock { $0.append(request) } },
            onNotice: { [self] notice in notices.withLock { $0.append(notice) } }))

    func type(_ text: String) {
        for character in text {
            pipeline.handle(keyEvent(kVK_ANSI_A, String(character)))
        }
    }
}

@Suite struct KeyLaneTests {
    @Test func newObserverFirstEventSendsOther() {
        let f = PipelineFixture()
        f.type("ab")
        #expect(f.sink.keys == ["OTHER", "a", "b"], "a window left from before can never complete a keyword")
    }

    @Test func inputMethodActiveSendsOther() {
        let f = PipelineFixture()
        f.type("a")
        f.lane.isInputMethodActive.store(true, ordering: .relaxed)
        f.type("b")
        #expect(f.sink.keys.suffix(1) == ["OTHER"])
    }

    @Test func flashWindowKeySendsOther() {
        let f = PipelineFixture()
        f.lane.isFlashWindowKey.store(true, ordering: .relaxed)
        f.type("tk")
        #expect(!f.sink.keys.contains("t"), "nothing typed inside Flash reaches the core as a letter")
    }

    @MainActor
    @Test func secureInputEndSendsOneOther() {
        let f = PipelineFixture()
        var on = true
        let monitor = SecureInputMonitor(lane: f.lane, read: { on })
        monitor.check()
        let loaded1 = f.lane.isSecureInputOn.load(ordering: .relaxed)
        #expect(loaded1)
        f.type("a")
        on = false
        monitor.check()
        monitor.check()
        let loaded2 = f.lane.isSecureInputOn.load(ordering: .relaxed)
        #expect(!loaded2)
        f.type("b")
        #expect(f.sink.keys == ["OTHER", "a", "OTHER", "b"])
    }

    @Test func appActivationSendsOneOtherBeforeTheNextKey() {
        let f = PipelineFixture()
        f.type("a")
        f.lane.bumpOther(abort: true)
        #expect(f.sink.keys == ["OTHER", "a"], "nothing reaches the core until the next key")
        f.type("b")
        #expect(f.sink.keys == ["OTHER", "a", "OTHER", "b"])
    }

    @Test func generationBumpedTwiceSendsOneOther() {
        let f = PipelineFixture()
        f.type("a")
        f.lane.bumpOther()
        f.lane.bumpOther()
        f.type("b")
        #expect(f.sink.keys == ["OTHER", "a", "OTHER", "b"])
    }

    @Test func noOtherWithoutANewKey() {
        let f = PipelineFixture()
        f.type("a")
        for _ in 0..<5 { f.lane.bumpOther() }
        #expect(f.sink.keys == ["OTHER", "a"], "the lane never calls the core on its own")
    }

    @Test func ownEventsAreDroppedByTag() {
        let f = PipelineFixture()
        var own = keyEvent(kVK_ANSI_A, "a")
        own.userData = OwnEventTag.userData
        f.pipeline.handle(own)
        #expect(f.sink.keys.isEmpty)
        let loaded3 = f.lane.ownByTag.load(ordering: .relaxed)
        #expect(loaded3 == 1)
    }

    @Test func ownEventsAreDroppedByPid() {
        let f = PipelineFixture()
        var own = keyEvent(kVK_ANSI_A, "a")
        own.sourcePID = f.ownPID
        f.pipeline.handle(own)
        #expect(f.sink.keys.isEmpty)
        let loaded4 = f.lane.ownByPID.load(ordering: .relaxed)
        #expect(loaded4 == 1)
        let loaded5 = f.lane.ownDropped.load(ordering: .relaxed)
        #expect(loaded5 == 1)
    }

    @Test func foreignEventsPass() {
        let f = PipelineFixture()
        var foreign = keyEvent(kVK_ANSI_A, "a")
        foreign.sourcePID = 12
        foreign.userData = 99
        f.pipeline.handle(foreign)
        #expect(f.sink.keys == ["OTHER", "a"])
    }

    @Test func injectionEndBumpsTheGeneration() {
        let f = PipelineFixture()
        let before = f.lane.otherGeneration.load(ordering: .relaxed)
        let performer = ExpansionPerformer(
            lane: f.lane, injector: KeyInjector(poster: RecordingPoster(), lane: f.lane, sleep: { _ in }),
            dispatch: ExpansionDispatch(enqueue: { $0() }, pasting: { nil }, report: { _ in }))
        f.lane.canPostNow.store(true, ordering: .relaxed)
        f.lane.canListenNow.store(true, ordering: .relaxed)
        let token = f.lane.markPending()
        performer.submit(ExpansionRequest(erase: 2, text: "hi", mode: .type, seenAt: 0, token: token))
        let loaded6 = f.lane.otherGeneration.load(ordering: .relaxed)
        #expect(loaded6 != before, "the core's armed echo is disarmed")
    }

    @Test func keyTypedIsCalledFromOneThreadOnly() {
        let f = PipelineFixture()
        let done = DispatchSemaphore(value: 0)
        let thread = Thread {
            for index in 0..<10_000 {
                f.pipeline.handle(keyEvent(kVK_ANSI_A, "a"))
                if index % 100 == 0 { f.lane.bumpOther() }
            }
            done.signal()
        }
        thread.name = "flash.keys"
        thread.start()
        // The main thread only writes the lane meanwhile.
        for _ in 0..<1000 { f.lane.bumpOther(abort: true) }
        done.wait()
        #expect(f.sink.threads == ["flash.keys"])
    }

    @Test func teardownSendsOtherOnTheKeyThread() {
        let f = PipelineFixture()
        let done = DispatchSemaphore(value: 0)
        let thread = Thread {
            f.type("tk")
            f.pipeline.teardown()
            done.signal()
        }
        thread.name = "flash.keys"
        thread.start()
        done.wait()
        #expect(f.sink.keys.last == "OTHER")
        #expect(f.sink.threads == ["flash.keys"])
    }

    @Test func foreignEventCancelsThePendingExpansion() {
        let f = PipelineFixture()
        f.sink.answer("tktk", with: .expand(erase: 4, text: "done", mode: .type))
        f.type("tktk")
        #expect(f.expansions.withLock { $0.count } == 1)
        let token = f.expansions.withLock { $0[0].token }
        f.type("x")
        #expect(!f.lane.claim(token), "the injector finds it cancelled and posts nothing")
        let loaded7 = f.lane.expandCancelled.load(ordering: .relaxed)
        #expect(loaded7 == 1)
    }

    @Test func cancelBumpsTheGeneration() {
        let lane = KeyLane()
        _ = lane.markPending()
        let before = lane.otherGeneration.load(ordering: .relaxed)
        #expect(lane.cancelPending())
        let loaded8 = lane.otherGeneration.load(ordering: .relaxed)
        #expect(loaded8 != before)
        #expect(!lane.cancelPending(), "nothing left to cancel")
    }

    @Test func mouseDownSendsOtherAndAsksMainToCheck() {
        let f = PipelineFixture()
        f.type("a")
        let abort = f.lane.abortGeneration.load(ordering: .relaxed)
        f.pipeline.handle(ObservedEvent(kind: .mouseDown))
        #expect(f.sink.keys == ["OTHER", "a", "OTHER"])
        let loaded9 = f.lane.abortGeneration.load(ordering: .relaxed)
        #expect(loaded9 != abort)
        #expect(f.notices.withLock { $0 } == [.mouseDown])
    }

    @MainActor
    @Test func observerIsRetainedByItsThread() async {
        // The tap's context lives as long as its thread: dropping every outside reference leaves
        // the running thread holding it.
        weak var weakContext: TapContext?
        do {
            let context = TapContext(onEvent: { _ in }, onStop: {})
            weakContext = context
            let gate = DispatchSemaphore(value: 0)
            let thread = Thread { [context] in
                _ = context.isRunning
                gate.wait()
            }
            thread.start()
            #expect(weakContext != nil)
            gate.signal()
        }
        #expect(await eventually { weakContext == nil }, "released once the thread ends")
    }
}

@Suite struct KeyTranslatorTests {
    /// The layout of the Mac the tests run on, published as the input-source watcher would.
    @MainActor
    func slot() -> LayoutSlot? {
        guard let layout = KeyboardLayoutBytes.current() else { return nil }
        let slot = LayoutSlot()
        slot.publish(layout)
        return slot
    }

    @MainActor
    @Test func aStringlessKeyIsTranslatedWithTheLayout() throws {
        let slot = try #require(slot())
        let translator = KeyTranslator(slot: slot)
        let lower = translator.translate(keyCode: UInt16(kVK_ANSI_A), flags: [])
        let upper = translator.translate(keyCode: UInt16(kVK_ANSI_A), flags: .maskShift)
        #expect(lower.count == 1 && upper.count == 1)
        #expect(lower != upper, "Shift changes the letter")
    }

    @MainActor
    @Test func aDeadKeySendsNothingAndItsAccentArrivesWithTheNextKey() throws {
        let slot = try #require(slot())
        let translator = KeyTranslator(slot: slot)
        // Option+E is a dead key on the ABC and U.S. layouts the real-app tests need.
        let dead = translator.translate(keyCode: UInt16(kVK_ANSI_E), flags: .maskAlternate)
        guard dead.count == 0 else { return }
        let composed = translator.translate(keyCode: UInt16(kVK_ANSI_E), flags: [])
        #expect(composed == KeyUnits("é".utf16))
        translator.reset()
        _ = translator.translate(keyCode: UInt16(kVK_ANSI_E), flags: .maskAlternate)
        translator.reset()
        #expect(translator.translate(keyCode: UInt16(kVK_ANSI_E), flags: []) == KeyUnits("e".utf16))
    }

    @Test func withoutALayoutNothingIsTranslated() {
        #expect(KeyTranslator(slot: LayoutSlot()).translate(keyCode: UInt16(kVK_ANSI_A), flags: []).count == 0)
    }

    @MainActor
    @Test func theKeyPathFillsAStringlessKey() throws {
        let f = PipelineFixture()
        let layout = try #require(KeyboardLayoutBytes.current())
        f.lane.layout.publish(layout)
        var event = keyEvent(kVK_ANSI_A, "")
        event.units = KeyUnits()
        f.pipeline.handle(event)
        #expect(f.sink.keys.count == 2, "the OTHER of a new observer, then the translated letter")
        #expect(f.lane.emptyKeys.load(ordering: .relaxed) == 1)
    }
}
