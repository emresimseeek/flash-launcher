import AppKit
import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private let testRandomKey: [UInt8] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
]

private func realTemplateCore(_ label: String) throws -> (Core, URL) {
    let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("flash-tpl-test-\(label)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let core = try Core(dataDirectory: dir, features: [.snippetTemplates], randomKey: testRandomKey) { _ in }
    return (core, dir)
}

private func readyLane() -> KeyLane {
    let lane = KeyLane()
    lane.canPostNow.store(true, ordering: .relaxed)
    lane.canListenNow.store(true, ordering: .relaxed)
    return lane
}

@MainActor
private final class TemplateFakePaster: ExpansionPasting {
    var allowed = true
    var prepared = true
    var pastedTexts: [String] = []
    var holdAfterPost = false
    var pendingAfterPost: (@MainActor () -> Void)?

    func allowPost() -> Bool { allowed }
    func prepareTemporaryPaste() -> Bool { prepared }
    func pasteKeyCode() -> UInt16 { UInt16(kVK_ANSI_V) }

    func paste(_ text: String, restore: Bool) -> PasteOutcome {
        paste(text, restore: restore, afterPost: nil)
    }

    func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome {
        pastedTexts.append(text)
        if holdAfterPost {
            pendingAfterPost = afterPost
        } else {
            afterPost?()
        }
        return .started
    }
}

@MainActor
private final class TemplateFakeOwnWrites: OwnPasteboardWrites {
    var temporary: Set<Int> = []
    var staying: Set<Int> = []
    func isOwnWrite(_ changeCount: Int) -> Bool { temporary.contains(changeCount) || staying.contains(changeCount) }
    func isStayingOwnWrite(_ changeCount: Int) -> Bool { staying.contains(changeCount) }
}

@Suite("Snippet templates")
@MainActor
struct SnippetTemplateTests {
    // MARK: - Date words

    @Test func dateWordsForPOSIXAreExact() {
        let raw = DateWords.build(locale: Locale(identifier: "en_US_POSIX"))
        let lines = raw.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        #expect(lines.count == 67)
        let monthsWide = [
            "January", "February", "March", "April", "May", "June",
            "July", "August", "September", "October", "November", "December",
        ]
        let monthsShort = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        let weekdaysWide = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
        let weekdaysShort = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        #expect(Array(lines[3..<15]) == monthsWide)
        #expect(Array(lines[15..<27]) == monthsShort)
        #expect(Array(lines[27..<39]) == monthsWide)
        #expect(Array(lines[39..<51]) == monthsShort)
        #expect(Array(lines[51..<58]) == weekdaysWide)
        #expect(Array(lines[58..<65]) == weekdaysShort)
        #expect(lines[65] == "AM")
        #expect(lines[66] == "PM")
    }

    @Test func dateWordsKeepTheirShapeForEnGBAndTrTR() throws {
        let (core, dir) = try realTemplateCore("words-shape")
        defer { try? FileManager.default.removeItem(at: dir) }
        for id in ["en_GB", "tr_TR"] {
            let locale = Locale(identifier: id)
            let raw = DateWords.build(locale: locale)
            let lines = raw.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
            #expect(lines.count == 67)
            let df = DateFormatter()
            df.locale = locale
            df.calendar = Calendar(identifier: .gregorian)
            #expect(Array(lines[3..<15]) == df.monthSymbols)
            #expect(Array(lines[15..<27]) == df.shortMonthSymbols)
            #expect(Array(lines[27..<39]) == df.standaloneMonthSymbols)
            #expect(Array(lines[39..<51]) == df.shortStandaloneMonthSymbols)
            #expect(Array(lines[51..<58]) == df.weekdaySymbols)
            #expect(Array(lines[58..<65]) == df.shortWeekdaySymbols)
            #expect(lines[65] == df.amSymbol)
            #expect(lines[66] == df.pmSymbol)
            let rendered = try core.renderSnippet(
                "{date}|{time}|{datetime}|{day}",
                request: SnippetRenderRequest(utcOffsetSeconds: 0, clipboardUnrecorded: false, dateWords: raw))
            #expect(!rendered.text.contains("{"))
        }
    }

    @Test func everyInstalledLocaleGivesWordsTheCoreAccepts() throws {
        let (core, dir) = try realTemplateCore("all-locales")
        defer { try? FileManager.default.removeItem(at: dir) }
        for id in Locale.availableIdentifiers {
            let raw = DateWords.build(locale: Locale(identifier: id))
            let rendered = try core.renderSnippet(
                "{date}|{time}|{datetime}|{day}",
                request: SnippetRenderRequest(utcOffsetSeconds: 0, clipboardUnrecorded: false, dateWords: raw))
            #expect(!rendered.text.contains("{"), "literal fallback for locale \(id): \(rendered.text)")
        }
    }

    @Test func wordsAreRebuiltOnALocaleChange() {
        let center = NotificationCenter()
        var current = Locale(identifier: "en_US_POSIX")
        let provider = DateWordsProvider(localeProvider: { current }, center: center)
        let first = provider.currentWords()
        #expect(first.contains("January"))
        current = Locale(identifier: "tr_TR")
        // Still cached until notification fires.
        #expect(provider.currentWords() == first)
        center.post(name: NSLocale.currentLocaleDidChangeNotification, object: nil)
        let rebuilt = provider.currentWords()
        #expect(rebuilt != first)
        #expect(rebuilt.contains("Ocak"))
    }

    // MARK: - Facts & Clipboard state

    @Test func theOffsetIsReadPerRender() {
        var tz = TimeZone(secondsFromGMT: 3 * 3600)!
        let provider = DateWordsProvider(timeZoneProvider: { tz })
        #expect(provider.utcOffsetSeconds() == 3 * 3600)
        tz = TimeZone(secondsFromGMT: -5 * 3600)!
        #expect(provider.utcOffsetSeconds() == -5 * 3600)
    }

    private func makeWatcher() -> (
        PasteboardWatcher, FakeClipboard, TemplateFakeOwnWrites, ManualScheduler, () -> [ClipCandidate]
    ) {
        let clipboard = FakeClipboard()
        let privacy = PasteboardPrivacy()
        let history = ActivationHistory()
        let timers = ManualTimers()
        let scheduler = ManualScheduler()
        let own = TemplateFakeOwnWrites()
        var captured: [ClipCandidate] = []
        let watcher = PasteboardWatcher(
            inputs: PasteboardWatcherInputs(
                source: clipboard, privacy: privacy, history: history, frontmost: { "com.example.App" }),
            runtime: PasteboardWatcherRuntime(timers: timers, probe: nil, log: RecordingLogSink()),
            capture: { captured.append($0) })
        watcher.own = own
        watcher.start(lowPower: false)
        return (watcher, clipboard, own, scheduler, { captured })
    }

    @Test func theClipboardIsUnrecordedAtLaunch() {
        let (watcher, _, _, _, _) = makeWatcher()
        #expect(watcher.isClipboardUnrecorded == true)
    }

    @Test func aRecordedCopyClearsTheFlag() {
        let (watcher, clipboard, _, _, captured) = makeWatcher()
        clipboard.setText("hello")
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)
        let cand = captured().last!
        watcher.noteCaptureDone(ClipCapture.Done(candidate: cand, doneAt: 1, skipped: nil, errorKind: nil))
        #expect(watcher.isClipboardUnrecorded == false)
    }

    @Test func ownWritesNeverMarkTheClipboardUnrecorded() {
        let (watcher, clipboard, own, _, captured) = makeWatcher()
        clipboard.setText("user copy")
        watcher.checkNow()
        watcher.noteCaptureDone(ClipCapture.Done(candidate: captured().last!, doneAt: 1, skipped: nil, errorKind: nil))
        #expect(watcher.isClipboardUnrecorded == false)

        // Temporary paste write + restore both marked as temporary own writes.
        clipboard.setText("temp paste")
        own.temporary.insert(clipboard.changeCount)
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == false)

        clipboard.setText("user copy")
        own.temporary.insert(clipboard.changeCount)
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == false)
    }

    @Test func aConcealedCopyMarksItUnrecorded() {
        let (watcher, clipboard, _, _, captured) = makeWatcher()
        clipboard.setText("recorded")
        watcher.checkNow()
        watcher.noteCaptureDone(ClipCapture.Done(candidate: captured().last!, doneAt: 1, skipped: nil, errorKind: nil))
        #expect(watcher.isClipboardUnrecorded == false)

        clipboard.setText("secret", extra: [ClipMarkers.concealed: Data()])
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)
    }

    @Test func ownWritesAfterAConcealedCopyKeepItUnrecorded() {
        let (watcher, clipboard, own, _, _) = makeWatcher()
        clipboard.setText("secret", extra: [ClipMarkers.concealed: Data()])
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)

        clipboard.setText("temp paste")
        own.temporary.insert(clipboard.changeCount)
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)

        clipboard.setText("secret")
        own.temporary.insert(clipboard.changeCount)
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)
    }

    @Test func aConcealedPasswordCopyMarksItUnrecorded() {
        let (watcher, clipboard, own, _, captured) = makeWatcher()
        clipboard.setText("recorded")
        watcher.checkNow()
        watcher.noteCaptureDone(ClipCapture.Done(candidate: captured().last!, doneAt: 1, skipped: nil, errorKind: nil))
        #expect(watcher.isClipboardUnrecorded == false)

        clipboard.setText("generated-password")
        own.staying.insert(clipboard.changeCount)
        watcher.checkNow()
        #expect(watcher.isClipboardUnrecorded == true)
    }

    @Test func aMissedCaptureDeadlineMarksItUnrecorded() {
        let (watcher, clipboard, _, scheduler, _) = makeWatcher()
        clipboard.setText("slow-capture")
        var received: Bool?
        watcher.prepareForTemplateRender(scheduler: scheduler, deadline: .milliseconds(500)) { unrecorded in
            received = unrecorded
        }
        #expect(received == nil)
        scheduler.advance(by: .milliseconds(500))
        #expect(received == true)
    }

    @Test func checkNowRunsBeforeATemplateRender() {
        let (watcher, clipboard, _, scheduler, captured) = makeWatcher()
        clipboard.setText("fresh-copy")
        var received: Bool?
        watcher.prepareForTemplateRender(scheduler: scheduler) { unrecorded in
            received = unrecorded
        }
        #expect(captured().count == 1)
        #expect(received == nil)
        watcher.noteCaptureDone(ClipCapture.Done(candidate: captured().last!, doneAt: 1, skipped: nil, errorKind: nil))
        #expect(received == false)
    }

    // MARK: - Performer & Caret steps

    @Test func theRenderNeverRunsOnTheInjectQueueOrMain() {
        let lane = readyLane()
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let steps = Mutex<[String]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { work in
                    steps.withLock { $0.append("inject") }
                    work()
                },
                renderEnqueue: { work in
                    steps.withLock { $0.append("render") }
                    work()
                },
                onMain: { work in
                    steps.withLock { $0.append("main") }
                    MainActor.assumeIsolated { work() }
                },
                pasting: { nil },
                prepareTemplateFacts: { done in
                    steps.withLock { $0.append("facts") }
                    done(SnippetRenderRequest())
                },
                renderTemplate: { _, _ in
                    steps.withLock { $0.append("core-render") }
                    return .success(RenderedSnippet(text: "ok", cursorAt: "ok".endIndex, mode: .type))
                },
                report: { _ in steps.withLock { $0.append("report") } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 3, text: "{date}", mode: .type, seenAt: 1, token: token, isTemplate: true))
        #expect(steps.withLock { $0 } == ["main", "facts", "render", "core-render", "inject", "report"])
    }

    @Test func aTemplateIsRenderedOffTheKeyThreadThenTyped() throws {
        let lane = readyLane()
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { nil },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in
                    let t = "D[]"
                    let idx = t.index(t.startIndex, offsetBy: 2)
                    return .success(RenderedSnippet(text: t, cursorAt: idx, mode: .type))
                },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 2, text: "D[{cursor}]", mode: .type, seenAt: 1, token: token, isTemplate: true))
        let recorded = reports.withLock { $0 }
        #expect(recorded.count == 1)
        #expect(recorded[0].isTemplate == true)
        #expect(recorded[0].caretSteps == 1)
        #expect(recorded[0].refused == nil)
        let leftArrows = poster.posted.filter { $0.key == UInt16(kVK_LeftArrow) }
        try #require(leftArrows.count == 2)
        #expect(leftArrows[0].flags == [.maskNumericPad, .maskSecondaryFn])
    }

    @Test func aRenderedTextWithANewlinePastes() {
        let lane = readyLane()
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let paster = TemplateFakePaster()
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { paster },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in
                    let t = "line1\nline2"
                    return .success(RenderedSnippet(text: t, cursorAt: t.endIndex, mode: .paste))
                },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 2, text: "{clipboard}", mode: .type, seenAt: 1, token: token, isTemplate: true))
        #expect(paster.pastedTexts == ["line1\nline2"])
        #expect(reports.withLock { $0.first?.mode } == .paste)
    }

    @Test func caretStepsCountGraphemes() {
        let combined = "e\u{0301}"  // é as e + combining acute
        let flag = "🇹🇷"
        let crlf = "\r\n"
        let text = "X\(combined)\(flag)\(crlf)"
        let afterX = text.index(after: text.startIndex)
        #expect(KeyInjector.caretStepCount(in: text, from: afterX) == 3)
    }

    @Test func caretStepsFollowAPasteHeldBackByAModifier() {
        let lane = readyLane()
        let poster = RecordingPoster()
        let nowNs = Mutex<UInt64>(1000)
        let injector = KeyInjector(
            poster: poster, lane: lane, sleep: { _ in },
            clock: {
                nowNs.withLock {
                    $0 += 100
                    return $0
                }
            })
        let paster = TemplateFakePaster()
        paster.holdAfterPost = true
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { paster },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in
                    let t = "hi\n[]"
                    let idx = t.index(before: t.endIndex)
                    return .success(RenderedSnippet(text: t, cursorAt: idx, mode: .paste))
                },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 2, text: "hi\n[{cursor}]", mode: .type, seenAt: 1, token: token, isTemplate: true))
        // Paste is held back waiting for modifiers: no arrow posted and no report yet.
        #expect(poster.posted.filter { $0.key == UInt16(kVK_LeftArrow) }.isEmpty)
        #expect(reports.withLock { $0.isEmpty })
        // Modifiers release -> paste completes -> arrow posted -> report emitted with lastAt after arrow.
        paster.pendingAfterPost?()
        #expect(poster.posted.filter { $0.key == UInt16(kVK_LeftArrow) }.count == 2)
        let recorded = reports.withLock { $0 }
        #expect(recorded.count == 1)
        #expect(recorded[0].lastAt > recorded[0].firstAt)
    }

    @Test func anAbortedRunPostsNoCaretSteps() {
        let lane = readyLane()
        let poster = RecordingPoster()
        poster.beforePost = { idx in
            if idx == 4 { lane.abortGeneration.wrappingAdd(1, ordering: .relaxed) }
        }
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { nil },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in
                    let t = "abcdef"
                    return .success(RenderedSnippet(text: t, cursorAt: t.startIndex, mode: .type))
                },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 2, text: "{cursor}abcdef", mode: .type, seenAt: 1, token: token, isTemplate: true))
        #expect(reports.withLock { $0.first?.wasAborted } == true)
        #expect(poster.posted.filter { $0.key == UInt16(kVK_LeftArrow) }.isEmpty)
    }

    @Test func aFailedRenderErasesNothing() {
        let lane = readyLane()
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { nil },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in .failure(FlashError(kind: .timeout, message: "clip wait timed out")) },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 3, text: "{clipboard}", mode: .type, seenAt: 1, token: token, isTemplate: true))
        #expect(poster.posted.isEmpty)
        #expect(reports.withLock { $0.first?.refused } == .render)
    }

    @Test func everyTemplateExitSendsOther() {
        func runCase(configure: (KeyLane, TemplateFakePaster) -> Void, renderOk: Bool = true) -> (
            UInt64, ExpansionReport?
        ) {
            let lane = readyLane()
            let poster = RecordingPoster()
            let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
            let paster = TemplateFakePaster()
            configure(lane, paster)
            let before = lane.otherGeneration.load(ordering: .relaxed)
            let report = Mutex<ExpansionReport?>(nil)
            let performer = ExpansionPerformer(
                lane: lane, injector: injector,
                dispatch: ExpansionDispatch(
                    enqueue: { $0() },
                    renderEnqueue: { $0() },
                    onMain: { work in MainActor.assumeIsolated { work() } },
                    pasting: { paster },
                    prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                    renderTemplate: { _, _ in
                        if renderOk {
                            return .success(RenderedSnippet(text: "a\nb", cursorAt: "a\nb".endIndex, mode: .paste))
                        }
                        return .failure(FlashError(kind: .timeout, message: "timeout"))
                    },
                    report: { rep in report.withLock { $0 = rep } }))
            let token = lane.markPending()
            performer.submit(
                ExpansionRequest(erase: 2, text: "{date}", mode: .type, seenAt: 1, token: token, isTemplate: true))
            let delta = lane.otherGeneration.load(ordering: .relaxed) &- before
            return (delta, report.withLock { $0 })
        }
        // Posted
        #expect(runCase(configure: { _, _ in }).0 >= 1)
        // Quitting
        #expect(runCase(configure: { lane, _ in lane.isQuitting.store(true, ordering: .relaxed) }).0 >= 1)
        // Permission missing
        #expect(runCase(configure: { lane, _ in lane.canPostNow.store(false, ordering: .relaxed) }).0 >= 1)
        // Secure input
        #expect(runCase(configure: { lane, _ in lane.isSecureInputOn.store(true, ordering: .relaxed) }).0 >= 1)
        // Clipboard refused
        #expect(runCase(configure: { _, paster in paster.prepared = false }).0 >= 1)
        // Failed render
        #expect(runCase(configure: { _, _ in }, renderOk: false).0 >= 1)
    }

    @Test func aKeyDuringTheRenderCancelsAndKeepsTheKeyword() {
        let lane = readyLane()
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let pendingRender = Mutex<(@Sendable () -> Void)?>(nil)
        let reports = Mutex<[ExpansionReport]>([])
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { work in pendingRender.withLock { $0 = work } },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { nil },
                prepareTemplateFacts: { done in done(SnippetRenderRequest()) },
                renderTemplate: { _, _ in .success(RenderedSnippet(text: "ok", cursorAt: "ok".endIndex, mode: .type)) },
                report: { rep in reports.withLock { $0.append(rep) } }))
        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(erase: 3, text: "{date}", mode: .type, seenAt: 1, token: token, isTemplate: true))
        // User types a key while render is in flight -> cancels pending token.
        _ = lane.cancelPending()
        let work = pendingRender.withLock { $0 }
        work?()
        #expect(poster.posted.isEmpty)
        #expect(reports.withLock { $0.first?.refused } == .cancelled)
    }

    // MARK: - Picks

    @Test func pasteSnippetRendersThenPastesAndStepsTheCaret() async {
        let fixture = ExecutorFixture()
        var caretSteps: [Int] = []
        fixture.executor.stepCaretLeft = { caretSteps.append($0) }
        fixture.executor.renderSnippet = { _, done in
            let text = "Hi []"
            done(.success(RenderedSnippet(text: text, cursorAt: text.index(before: text.endIndex), mode: .type)))
        }
        fixture.executor.perform(.pasteSnippet("Hi [{cursor}]"), row: nil, origin: .panel)
        await Task.yield()
        #expect(fixture.paster.pasted.map(\.0) == ["Hi []"])
        #expect(caretSteps == [1])
    }

    @Test func copySnippetCopiesWithoutTheCaretMark() {
        let fixture = ExecutorFixture()
        var caretSteps: [Int] = []
        fixture.executor.stepCaretLeft = { caretSteps.append($0) }
        fixture.executor.renderSnippet = { _, done in
            let text = "Hi []"
            done(.success(RenderedSnippet(text: text, cursorAt: text.index(before: text.endIndex), mode: .type)))
        }
        fixture.executor.perform(.copySnippet("Hi [{cursor}]"), row: nil, origin: .panel)
        #expect(fixture.pasteboard.copies == ["Hi []"])
        #expect(caretSteps.isEmpty)
    }

    // MARK: - Settings

    @Test func thePreviewShowsTheLatestRender() throws {
        let (core, dir) = try realTemplateCore("settings-preview")
        defer { try? FileManager.default.removeItem(at: dir) }
        var queued: [(@Sendable () -> Void, @MainActor () -> Void)] = []
        let model = SnippetEditorModel(core: core, runWrite: { work, done in queued.append((work, done)) })
        model.startNew()
        model.text = "First {date}"
        model.updatePreview()
        model.text = "Second {cursor}!"
        model.updatePreview()
        // Complete the second render first, then the stale first render: latest wins.
        queued[1].0()
        queued[1].1()
        #expect(model.preview?.displayText == "Second |!")
        queued[0].0()
        queued[0].1()
        #expect(model.preview?.displayText == "Second |!")
    }

    @Test func stopCancelsPendingCaptureWaitersAndTimers() {
        let (watcher, clipboard, _, scheduler, _) = makeWatcher()
        clipboard.setText("pending")
        var callbackCount = 0
        watcher.prepareForTemplateRender(scheduler: scheduler, deadline: .milliseconds(500)) { _ in
            callbackCount += 1
        }
        watcher.stop()
        // Scheduled timeout was cancelled; advancing past the deadline does not invoke done.
        scheduler.advance(by: .milliseconds(1_000))
        #expect(callbackCount == 0)
    }

    @Test func startNewDiscardsInFlightPreview() throws {
        let (core, dir) = try realTemplateCore("settings-start-new")
        defer { try? FileManager.default.removeItem(at: dir) }
        var queued: [(@Sendable () -> Void, @MainActor () -> Void)] = []
        let model = SnippetEditorModel(core: core, runWrite: { work, done in queued.append((work, done)) })
        model.startNew()
        model.text = "Old {date}"
        model.updatePreview()
        model.startNew()
        #expect(model.preview == nil)
        queued[0].0()
        queued[0].1()
        #expect(model.preview == nil)
    }

    @Test func thePreviewIsEmptyWhenNothingRenders() throws {
        let (core, dir) = try realTemplateCore("settings-preview-empty")
        defer { try? FileManager.default.removeItem(at: dir) }
        let model = SnippetEditorModel(
            core: core,
            runWrite: { work, done in
                work()
                done()
            })
        model.startNew()
        model.text = "plain text"
        model.updatePreview()
        #expect(model.preview == nil)
        model.text = "{dat}"
        model.updatePreview()
        #expect(model.preview == nil)
        model.text = "{cursor}"
        model.updatePreview()
        #expect(model.preview != nil)
    }

    @Test func everyInsertMenuItemIsAPlaceholder() throws {
        let (core, dir) = try realTemplateCore("settings-menu-items")
        defer { try? FileManager.default.removeItem(at: dir) }
        try core.addSnippet(name: "Sig", keyword: ";sig", text: "Best")
        try core.clipboardChanged(.text("clip-val", html: nil, rtf: nil), sourceApp: nil)
        for item in SnippetEditorModel.placeholderMenuItems {
            if item.snippet == "{argument name=\"\"}" { continue }
            let input = item.snippet == "{snippet name=\"\"}" ? "{snippet name=\"Sig\"}" : item.snippet
            let rendered = try core.renderSnippet(input, request: SnippetRenderRequest())
            #expect(rendered.text != input, "menu item \(item.title) stayed literal: \(input)")
        }
    }
}
