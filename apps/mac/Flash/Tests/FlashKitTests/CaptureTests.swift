import AppKit
import CoreGraphics
import Darwin
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class FakeScreenAccess: ScreenCaptureAccess, @unchecked Sendable {
    let lock = Mutex((granted: false, requests: 0))

    init(granted: Bool) {
        lock.withLock { $0.granted = granted }
    }

    var isGranted: Bool {
        lock.withLock { $0.granted }
    }

    func setGranted(_ value: Bool) {
        lock.withLock { $0.granted = value }
    }

    var requestCount: Int {
        lock.withLock { $0.requests }
    }

    @discardableResult
    func request() -> Bool {
        lock.withLock {
            $0.requests += 1
            return $0.granted
        }
    }
}

private final class FakeTextSession: VisionTextSession, @unchecked Sendable {
    let observations: [TextObservationBox]
    let onRecognize: @Sendable ([String]) -> Void

    init(observations: [TextObservationBox], onRecognize: @escaping @Sendable ([String]) -> Void = { _ in }) {
        self.observations = observations
        self.onRecognize = onRecognize
    }

    func recognizeObservations(
        at url: URL,
        level: ImageTextLevel,
        preferredLanguages: [String]
    ) throws -> [TextObservationBox] {
        onRecognize(preferredLanguages)
        return observations
    }
}

private final class FakeTextRecognizer: TextRecognizing, @unchecked Sendable {
    let result: RecognizedText
    let delayMs: UInt32
    let activeCount = Mutex(0)
    let lock = Mutex<[(url: URL, isMain: Bool, qos: qos_class_t, queueLabel: String, overlapped: Bool)]>([])

    init(result: RecognizedText, delayMs: UInt32 = 0) {
        self.result = result
        self.delayMs = delayMs
    }

    func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText {
        let overlapped = activeCount.withLock { count -> Bool in
            let wasBusy = count > 0
            count += 1
            return wasBusy
        }
        defer { activeCount.withLock { $0 -= 1 } }
        if delayMs > 0 {
            usleep(delayMs * 1_000)
        }
        let queueLabel = String(cString: __dispatch_queue_get_label(nil))
        lock.withLock {
            $0.append(
                (
                    url: url, isMain: Thread.isMainThread, qos: qos_class_self(), queueLabel: queueLabel,
                    overlapped: overlapped
                ))
        }
        return result
    }
}

@MainActor
private func waitForCondition(seconds: Int = 5, _ predicate: @escaping @MainActor () -> Bool) async -> Bool {
    let deadline = ContinuousClock.now + .seconds(seconds)
    while ContinuousClock.now < deadline {
        if predicate() { return true }
        try? await Task.sleep(for: .milliseconds(5))
    }
    return predicate()
}

private func renderTextPNG(text: String, to url: URL) throws {
    let width = 600
    let height = 140
    let rep = try #require(
        NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: width,
            pixelsHigh: height,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ))
    let context = try #require(NSGraphicsContext(bitmapImageRep: rep))
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    NSColor.white.setFill()
    NSRect(x: 0, y: 0, width: width, height: height).fill()
    let attrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 44, weight: .bold),
        .foregroundColor: NSColor.black,
    ]
    NSString(string: text).draw(at: NSPoint(x: 32, y: 42), withAttributes: attrs)
    NSGraphicsContext.restoreGraphicsState()
    let png = try #require(rep.representation(using: .png, properties: [:]))
    try png.write(to: url)
}

@MainActor
@Suite struct CaptureTests {
    @Test func captureHidesThePanelFirst() {
        let core = FakeCore()
        var events: [String] = []
        var scheduled: [@MainActor () -> Void] = []
        let coordinator = CaptureRunCoordinator(
            core: core,
            screenAccess: FakeScreenAccess(granted: true),
            requiresPreflight: true,
            recognizer: FakeTextRecognizer(result: .read(lines: [])),
            scheduleNextTurn: { scheduled.append($0) }
        )
        coordinator.hidePanel = { events.append("hide") }
        coordinator.runProgram = { key in
            events.append("run:\(key)")
            return 1
        }

        coordinator.start(itemKey: "capture:area", origin: .panel)
        #expect(events == ["hide"])
        #expect(scheduled.count == 1)

        scheduled[0]()
        #expect(events == ["hide", "run:capture:area"])
    }

    @Test func withoutAccessTheSheetOpensAndNothingRuns() {
        let core = FakeCore()
        let access = FakeScreenAccess(granted: false)
        var scheduled: [@MainActor () -> Void] = []
        var ran: [String] = []
        var openedSheet = 0
        let coordinator = CaptureRunCoordinator(
            core: core,
            screenAccess: access,
            requiresPreflight: true,
            recognizer: FakeTextRecognizer(result: .read(lines: [])),
            scheduleNextTurn: { scheduled.append($0) }
        )
        coordinator.runProgram = { key in
            ran.append(key)
            return 1
        }
        coordinator.onMissingScreenRecording = { openedSheet += 1 }

        coordinator.start(itemKey: "capture:text", origin: .panel)
        scheduled[0]()
        #expect(openedSheet == 1)
        #expect(ran.isEmpty)
        #expect(access.requestCount == 0)

        // End-to-end through AppDelegate: opens OnboardingPresenter with Screen Recording step.
        let scratch = Scratch("capture-missing-access")
        let harness = DelegateHarness(scratch: scratch)
        harness.access.listen = true
        harness.access.granted = true
        harness.services.screenCaptureAccess = FakeScreenAccess(granted: false)
        harness.services.captureRequiresPreflight = true
        let delegate = harness.start()
        defer { delegate.shutdown() }

        delegate.openPermissionSheet(trigger: .screenRecording)
        #expect(delegate.onboardingPresenter?.isVisible == true)
        #expect(delegate.onboardingPresenter?.model?.showsScreenRecordingStep == true)
    }

    @Test func withAccessTheRunStarts() {
        for (requiresPreflight, granted) in [(true, true), (false, false)] {
            let core = FakeCore()
            let access = FakeScreenAccess(granted: granted)
            var scheduled: [@MainActor () -> Void] = []
            var ran: [String] = []
            var openedSheet = 0
            let coordinator = CaptureRunCoordinator(
                core: core,
                screenAccess: access,
                requiresPreflight: requiresPreflight,
                recognizer: FakeTextRecognizer(result: .read(lines: [])),
                scheduleNextTurn: { scheduled.append($0) }
            )
            coordinator.runProgram = { key in
                ran.append(key)
                return 1
            }
            coordinator.onMissingScreenRecording = { openedSheet += 1 }

            coordinator.start(itemKey: "capture:text", origin: .panel)
            scheduled[0]()
            #expect(openedSheet == 0)
            #expect(ran == ["capture:text"])
        }
    }

    @Test func theSecondPressOpensThePane() {
        let access = FakeAccess(granted: true, listen: true)
        let screenAccess = FakeScreenAccess(granted: false)
        var opened: [URL] = []
        let panes272 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 0))
        let prompts = PermissionPrompts(
            access: access,
            gate: PostEventGate(access: access),
            screenAccess: screenAccess,
            panes: panes272,
            openURL: { opened.append($0) }
        )

        #expect(prompts.pressScreenRecording() == .promptedScreenRecording)
        #expect(screenAccess.requestCount == 1)
        #expect(opened.isEmpty)

        #expect(prompts.pressScreenRecording() == .openedPane)
        #expect(screenAccess.requestCount == 1)
        #expect(
            opened.map(\.absoluteString) == [
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture"
            ])

        let panes273 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))
        #expect(
            panes273.screenRecordingURL.absoluteString
                == "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension")

        // Through OnboardingModel when Accessibility already passes: 1st press prompts, 2nd opens pane.
        let modelAccess = FakeScreenAccess(granted: false)
        var modelOpened: [URL] = []
        let modelPrompts = PermissionPrompts(
            access: access,
            gate: PostEventGate(access: access),
            screenAccess: modelAccess,
            panes: panes272,
            openURL: { modelOpened.append($0) }
        )
        let model = OnboardingModel(prompts: modelPrompts, showsClipboardStep: false, showsScreenRecordingStep: true)
        #expect(model.openSystemSettings() == .promptedScreenRecording)
        #expect(modelAccess.requestCount == 1)
        #expect(model.openSystemSettings() == .openedPane)
        #expect(modelOpened.count == 1)
    }

    @Test func aRequestRunsOnTheUserInitiatedQueue() async {
        let core = FakeCore()
        let recognizer = FakeTextRecognizer(result: .read(lines: ["ok"]), delayMs: 15)
        let coordinator = CaptureRunCoordinator(core: core, recognizer: recognizer)

        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 1, path: "/tmp/one.png"))
        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 2, path: "/tmp/two.png"))

        let done = await waitForCondition {
            core.state.withLock { $0.imageTextAnswers.count == 2 }
        }
        #expect(done)
        let calls = recognizer.lock.withLock { $0 }
        #expect(calls.count == 2)
        #expect(calls.allSatisfy { !$0.isMain })
        #expect(calls.allSatisfy { $0.qos == QOS_CLASS_USER_INITIATED })
        #expect(calls.allSatisfy { $0.queueLabel == "flash.image_text" && !$0.overlapped })
        #expect(calls.map(\.url.lastPathComponent) == ["one.png", "two.png"])
    }

    @Test func readingOrderIsTopThenLeft() {
        // Vision bounding boxes are lower-left normalized: y=0 bottom, y=1 top.
        let observations = [
            TextObservationBox(text: "bottom", boundingBox: CGRect(x: 0.10, y: 0.15, width: 0.25, height: 0.05)),
            TextObservationBox(text: "top-right", boundingBox: CGRect(x: 0.60, y: 0.80, width: 0.20, height: 0.05)),
            TextObservationBox(text: "top-left", boundingBox: CGRect(x: 0.10, y: 0.81, width: 0.20, height: 0.05)),
            TextObservationBox(text: "mid-right", boundingBox: CGRect(x: 0.55, y: 0.48, width: 0.20, height: 0.05)),
            TextObservationBox(text: "mid-left", boundingBox: CGRect(x: 0.12, y: 0.49, width: 0.20, height: 0.05)),
        ]
        let ordered = VisionTextRecognizer.orderObservations(observations)
        #expect(ordered == ["top-left", "top-right", "mid-left", "mid-right", "bottom"])
    }

    @Test func languagesAreThePreferredOnesThatAreSupported() {
        let supported = ["en-US", "fr-FR", "tr-TR", "de-DE", "zh-Hans", "zh-Hant"]
        let chosen = VisionTextRecognizer.preferredSupportedLanguages(
            preferred: ["xx-ZZ", "tr", "en-GB", "zh-Hans-CN", "tr-TR", "de-DE"],
            supported: supported
        )
        #expect(chosen == ["tr-TR", "en-US", "zh-Hans", "de-DE"])
    }

    @Test func noVisionObjectBeforeTheFirstRequest() throws {
        let scratch = Scratch("capture-lazy-vision")
        let img = scratch.url.appendingPathComponent("real.png")
        try Data([0x89, 0x50, 0x4E, 0x47]).write(to: img)

        let creations = Mutex(0)
        let recognizer = VisionTextRecognizer(
            preferredLanguages: { ["en-US"] },
            makeSession: {
                creations.withLock { $0 += 1 }
                return FakeTextSession(observations: [
                    TextObservationBox(text: "hello", boundingBox: CGRect(x: 0.1, y: 0.5, width: 0.2, height: 0.1))
                ])
            }
        )
        #expect(creations.withLock { $0 } == 0)
        let result = recognizer.recognize(img)
        #expect(result == .read(lines: ["hello"]))
        #expect(creations.withLock { $0 } == 1)
    }

    @Test func aNotReadAnswerIsSentWhenTheFileIsMissing() async {
        let core = FakeCore()
        let scratch = Scratch("capture-missing-file")
        let missing = scratch.url.appendingPathComponent("does-not-exist.png")
        let timingFile = scratch.url.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingFile)
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: VisionTextRecognizer(),
            probe: probe
        )

        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .screenArea, requestID: 42, path: missing.path(percentEncoded: false))
        )
        let answered = await waitForCondition {
            core.state.withLock { $0.imageTextAnswers.count == 1 }
        }
        #expect(answered)
        let answer = core.state.withLock { $0.imageTextAnswers[0] }
        #expect(answer.requestID == 42)
        #expect(answer.status == .notRead)
        #expect(answer.text.isEmpty)
        probe.flush()
        let logText = (try? String(contentsOf: timingFile, encoding: .utf8)) ?? ""
        #expect(logText.contains("image_text read purpose=screen_area level=accurate result=not_read lines=0 ms="))
        #expect(!logText.contains("does-not-exist.png"))
    }

    @Test func messageActionShowsTheStatusLine() async {
        let core = FakeCore()
        core.state.withLock {
            $0.imageTextResult = .success(.showMessage("No text found in that area."))
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: []))
        var shownMessages: [String] = []
        let coordinator = CaptureRunCoordinator(core: core, recognizer: recognizer)
        coordinator.showMessageInPanel = { shownMessages.append($0) }

        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 9, path: "/tmp/x.png"))
        let settled = await waitForCondition { !shownMessages.isEmpty }
        #expect(settled)
        #expect(shownMessages == ["No text found in that area."])
    }

    @Test func recordModeAlwaysInstallsTheCaptureFake() throws {
        // Without --capture-fixture: installs empty Data() fake before any run.
        let scratchEmpty = Scratch("capture-record-empty")
        let hEmpty = DelegateHarness(scratch: scratchEmpty)
        let logEmpty = scratchEmpty.url.appendingPathComponent("timing-empty.log").path(percentEncoded: false)
        hEmpty.services.arguments.append(contentsOf: ["--timing-file", logEmpty, "--system-runner", "record"])
        let dEmpty = hEmpty.start()
        defer { dEmpty.shutdown() }
        #expect(hEmpty.core.state.withLock { $0.captureFakes == [Data()] })
        #expect(dEmpty.executor?.onRecordProgram?("capture") == false)

        // With --capture-fixture: installs the exact fixture bytes before any run.
        let scratchFixture = Scratch("capture-record-fixture")
        let pngURL = scratchFixture.url.appendingPathComponent("fixture.png")
        let pngBytes = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        try pngBytes.write(to: pngURL)
        let hFixture = DelegateHarness(scratch: scratchFixture)
        let logFixture = scratchFixture.url.appendingPathComponent("timing-fixture.log").path(percentEncoded: false)
        hFixture.services.arguments.append(contentsOf: [
            "--timing-file", logFixture,
            "--system-runner", "record",
            "--capture-fixture", pngURL.path(percentEncoded: false),
        ])
        let dFixture = hFixture.start()
        defer { dFixture.shutdown() }
        #expect(hFixture.core.state.withLock { $0.captureFakes == [pngBytes] })
        #expect(hFixture.core.state.withLock { $0.calls.contains("testSetCaptureFake") })
        #expect(dFixture.executor?.onRecordProgram?("capture") == false)
    }

    @Test func captureFixtureParsingNeedsTimingFile() {
        let withoutTiming = DataPaths.resolve(arguments: ["--capture-fixture", "/tmp/shot.png"])
        #expect(withoutTiming.switches.captureFixture == nil)

        let withTiming = DataPaths.resolve(arguments: [
            "--timing-file", "/tmp/t.log",
            "--capture-fixture", "/tmp/shot.png",
        ])
        #expect(withTiming.switches.captureFixture?.path(percentEncoded: false) == "/tmp/shot.png")
    }

    @Test func captureProgramDoneMapsStatusAndEscSilence() {
        let core = FakeCore()
        let scratch = Scratch("capture-program-done")
        let timingFile = scratch.url.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingFile)
        var scheduled: [@MainActor () -> Void] = []
        var nextID: UInt64 = 50
        var statuses: [(String?, ActionFailureKind, ActionOrigin)] = []
        let coordinator = CaptureRunCoordinator(
            core: core,
            screenAccess: FakeScreenAccess(granted: true),
            requiresPreflight: true,
            recognizer: FakeTextRecognizer(result: .read(lines: [])),
            probe: probe,
            scheduleNextTurn: { scheduled.append($0) }
        )
        coordinator.runProgram = { (_: String) throws(FlashError) -> UInt64 in
            defer { nextID += 1 }
            return nextID
        }
        coordinator.onStatus = { text, kind, origin in
            statuses.append((text, kind, origin))
        }

        let cases: [(ProgramOutcome, Int32, String?)] = [
            (.exited, 1, nil),
            (.notStarted, 0, CaptureRunCoordinator.failedToolMessage),
            (.timedOut, 0, CaptureRunCoordinator.failedToolMessage),
            (.busy, 0, CaptureRunCoordinator.busyMessage),
            (.alreadyRunning, 0, CaptureRunCoordinator.alreadyRunningMessage),
        ]
        for (idx, (outcome, code, want)) in cases.enumerated() {
            statuses.removeAll()
            coordinator.start(itemKey: "capture:text", origin: .panel)
            scheduled[idx]()
            #expect(statuses.count == 1)
            #expect(statuses[0].0 == nil && statuses[0].1 == .program)
            statuses.removeAll()
            let handled = coordinator.handleProgramDone(
                itemKey: "capture:text",
                done: ProgramDone(outcome: outcome, runID: 50 + UInt64(idx), plugin: 51, exitCode: code),
                origin: .panel
            )
            #expect(handled)
            #expect(statuses.count == 1)
            #expect(statuses[0].0 == want)
            #expect(statuses[0].1 == .program)
        }
        probe.flush()
        let logText = (try? String(contentsOf: timingFile, encoding: .utf8)) ?? ""
        #expect(logText.contains("capture run mode=text outcome=exited ms="))
        #expect(logText.contains("capture run mode=text outcome=timed_out ms="))
    }

    @Test func fastOcrShowMessageIsNotWipedByLateProgramDone() async {
        let core = FakeCore()
        core.state.withLock {
            $0.imageTextResult = .success(.showMessage("No text found in that area."))
        }
        let model = AppModel()
        model.actionFinished("Stale previous failure", kind: .program)
        var scheduled: [@MainActor () -> Void] = []
        var shownInPanel = 0
        var clearCallsAfterShow = 0
        let coordinator = CaptureRunCoordinator(
            core: core,
            screenAccess: FakeScreenAccess(granted: true),
            requiresPreflight: true,
            recognizer: FakeTextRecognizer(result: .read(lines: [])),
            scheduleNextTurn: { scheduled.append($0) }
        )
        coordinator.runProgram = { _ in 77 }
        coordinator.onStatus = { text, kind, _ in
            if text == nil, kind == .program, shownInPanel > 0 {
                clearCallsAfterShow += 1
            }
            model.actionFinished(text, kind: kind)
        }
        coordinator.showMessageInPanel = { message in
            shownInPanel += 1
            model.actionFinished(message, kind: .program)
        }

        coordinator.start(itemKey: "capture:text", origin: .panel)
        #expect(model.statusLine == nil, "start must clear any stale .program error immediately")
        scheduled[0]()

        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 1, path: "/tmp/empty.png"))
        let ocrDelivered = await waitForCondition { shownInPanel == 1 }
        #expect(ocrDelivered)
        #expect(model.statusLine == "No text found in that area.")

        let handled = coordinator.handleProgramDone(
            itemKey: "capture:text",
            done: ProgramDone(outcome: .exited, runID: 77, plugin: 51, exitCode: 0),
            origin: .panel
        )
        #expect(handled)
        #expect(clearCallsAfterShow == 0)
        #expect(model.statusLine == "No text found in that area.")
    }

    @Test func shutdownCancelsQueuedOcrAndDrainsQueue() {
        final class BlockingRecognizer: TextRecognizing, @unchecked Sendable {
            let entered = DispatchSemaphore(value: 0)
            let release = DispatchSemaphore(value: 0)
            let calls = Mutex<[URL]>([])

            func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText {
                let first = calls.withLock { list -> Bool in
                    let isFirst = list.isEmpty
                    list.append(url)
                    return isFirst
                }
                if first {
                    entered.signal()
                    _ = release.wait(timeout: .now() + .seconds(5))
                }
                return .read(lines: ["late"])
            }
        }

        let core = FakeCore()
        let recognizer = BlockingRecognizer()
        let coordinator = CaptureRunCoordinator(core: core, recognizer: recognizer)

        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 1, path: "/tmp/one.png"))
        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 2, path: "/tmp/two.png"))

        #expect(recognizer.entered.wait(timeout: .now() + .seconds(5)) == .success)
        recognizer.release.signal()
        coordinator.shutdown()

        // Shutdown already drained ocrQueue synchronously: queued closures and core answers are skipped.
        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 3, path: "/tmp/three.png"))
        #expect(recognizer.calls.withLock { $0.map(\.lastPathComponent) } == ["one.png"])
        #expect(core.state.withLock { $0.imageTextAnswers.isEmpty })

        // End-to-end AppDelegate.shutdown() drains a slow in-flight OCR call before core/log teardown.
        final class SlowDrainingRecognizer: TextRecognizing, @unchecked Sendable {
            let entered = DispatchSemaphore(value: 0)
            let finished = Mutex(false)
            let sawLogClosed = Mutex(false)
            let isLogClosed: @Sendable () -> Bool

            init(isLogClosed: @escaping @Sendable () -> Bool) {
                self.isLogClosed = isLogClosed
            }

            func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText {
                entered.signal()
                usleep(200_000)
                sawLogClosed.withLock { $0 = isLogClosed() }
                finished.withLock { $0 = true }
                return .read(lines: ["done"])
            }
        }

        let scratch = Scratch("capture-shutdown-drain")
        let harness = DelegateHarness(scratch: scratch)
        final class LogState: @unchecked Sendable {
            let closed = Mutex(false)
        }
        let logState = LogState()
        let slowRecognizer = SlowDrainingRecognizer(isLogClosed: { logState.closed.withLock { $0 } })
        harness.services.textRecognizer = slowRecognizer
        harness.services.shutdownLog = { logState.closed.withLock { $0 = true } }
        let delegate = harness.start()

        delegate.handle(.imageTextWanted(ImageTextRequest(purpose: .screenArea, requestID: 4, path: "/tmp/four.png")))
        #expect(slowRecognizer.entered.wait(timeout: .now() + .seconds(5)) == .success)
        delegate.shutdown()

        #expect(slowRecognizer.finished.withLock { $0 })
        #expect(!slowRecognizer.sawLogClosed.withLock { $0 })
        #expect(logState.closed.withLock { $0 })
        #expect(harness.core.state.withLock { $0.imageTextAnswers.isEmpty })
    }

    @Test func screenRecordingTriggerWithoutAccessibilityAlignsModelAndPoller() {
        let access = FakeAccess(granted: false, listen: false)
        let screenAccess = FakeScreenAccess(granted: false)
        var opened: [URL] = []
        let panes = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 0))
        let prompts = PermissionPrompts(
            access: access,
            gate: PostEventGate(access: access),
            screenAccess: screenAccess,
            panes: panes,
            openURL: { opened.append($0) }
        )

        let model = OnboardingModel(prompts: prompts, showsClipboardStep: false, showsScreenRecordingStep: true)
        #expect(model.usesScreenRecordingPrimary)
        #expect(model.why == "Flash needs \(panes.screenRecordingName) to capture and read text from your screen.")
        #expect(model.openSystemSettings() == .promptedScreenRecording)
        #expect(screenAccess.requestCount == 1)
        #expect(access.listenRequests == 0 && access.requests == 0)
        #expect(model.openSystemSettings() == .openedPane)
        #expect(opened.map(\.absoluteString) == [panes.screenRecordingURL.absoluteString])

        // Once Screen Recording passes while Accessibility is still missing, model falls back to Accessibility.
        screenAccess.setGranted(true)
        #expect(!model.usesScreenRecordingPrimary)
        #expect(model.why == "Flash needs \(panes.accessibilityName) to expand snippets and paste into other apps.")
        #expect(model.openSystemSettings() == .promptedListen)
        #expect(access.listenRequests == 1)

        // Presenter launched for .screenRecording while !isGranted && !isScreenRecordingGranted polls Screen Recording.
        screenAccess.setGranted(false)
        let timers = ManualTimers()
        var orderFrontCount = 0
        let presenter = OnboardingPresenter(prompts: prompts, timers: timers) {
            let window = HostedWindowController(
                spec: HostedWindowSpec(
                    title: "Flash", identifier: "flash.onboarding", size: NSSize(width: 1, height: 1),
                    autosaveName: nil),
                activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
            window.orderFront = { _ in orderFrontCount += 1 }
            return window
        }
        var grantedCount = 0
        presenter.onGranted = { grantedCount += 1 }

        presenter.show(on: nil, clipboardStep: false, screenRecordingStep: true)
        #expect(presenter.isPolling)
        #expect(orderFrontCount == 1)
        timers.fire()
        #expect(grantedCount == 0 && presenter.isVisible)
        screenAccess.setGranted(true)
        timers.fire()
        #expect(grantedCount == 1 && !presenter.isVisible && !presenter.isPolling)

        // Existing Accessibility window upgraded with screenRecordingStep brings window to front and requires both.
        screenAccess.setGranted(false)
        presenter.show(on: nil, clipboardStep: false, screenRecordingStep: false)
        #expect(orderFrontCount == 2)
        #expect(presenter.isPolling)
        #expect(presenter.model?.usesScreenRecordingPrimary == false)

        presenter.show(on: nil, clipboardStep: false, screenRecordingStep: true)
        #expect(orderFrontCount == 3)
        #expect(presenter.model?.showsScreenRecordingStep == true)
        #expect(presenter.model?.usesScreenRecordingPrimary == true)
        access.granted = true
        access.listen = true
        timers.fire()
        #expect(grantedCount == 1 && presenter.isVisible && presenter.isPolling)
        screenAccess.setGranted(true)
        timers.fire()
        #expect(grantedCount == 2 && !presenter.isVisible && !presenter.isPolling)

        // End-to-end through AppDelegate when both Accessibility and Screen Recording are denied.
        let scratch = Scratch("capture-both-denied")
        let harness = DelegateHarness(scratch: scratch)
        harness.access.listen = false
        harness.access.granted = false
        let appScreenAccess = FakeScreenAccess(granted: false)
        harness.services.screenCaptureAccess = appScreenAccess
        let delegate = harness.start()
        defer { delegate.shutdown() }

        delegate.openPermissionSheet(trigger: .screenRecording)
        #expect(delegate.onboardingPresenter?.isVisible == true)
        #expect(delegate.onboardingPresenter?.model?.showsScreenRecordingStep == true)
        #expect(delegate.onboardingPresenter?.model?.usesScreenRecordingPrimary == true)
        #expect(delegate.onboardingPresenter?.model?.openSystemSettings() == .promptedScreenRecording)
        #expect(appScreenAccess.requestCount == 1)
    }

    @Test func realVisionRecognizesSyntheticTextFixture() throws {
        let scratch = Scratch("capture-real-ocr")
        let pngURL = scratch.url.appendingPathComponent("ocr.png")
        try renderTextPNG(text: "FLASH OCR 4217", to: pngURL)
        let recognizer = VisionTextRecognizer()
        let recognized = recognizer.recognize(pngURL)
        guard case .read(let lines) = recognized else {
            Issue.record("expected .read from real Vision OCR")
            return
        }
        let joined = lines.joined(separator: "\n")
        #expect(joined.contains("FLASH") && joined.contains("4217"))
    }

    @Test func theBackgroundLaneReadsOneAtATime() {
        let scratch = Scratch("bg-lane-serial")
        let imagesDir = scratch.url.appendingPathComponent("images", isDirectory: true)
        try? FileManager.default.createDirectory(at: imagesDir, withIntermediateDirectories: true)
        let img1 = imagesDir.appendingPathComponent("a.png").path(percentEncoded: false)
        let img2 = imagesDir.appendingPathComponent("b.png").path(percentEncoded: false)
        FileManager.default.createFile(atPath: img1, contents: Data([0x89, 0x50, 0x4E, 0x47]))
        FileManager.default.createFile(atPath: img2, contents: Data([0x89, 0x50, 0x4E, 0x47]))

        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: ["BG"]), delayMs: 25)
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            clipImagesDir: imagesDir
        )
        defer { coordinator.shutdown() }

        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .clip, requestID: 10, path: img1, level: .fast))
        coordinator.handleImageTextWanted(ImageTextRequest(purpose: .clip, requestID: 11, path: img2, level: .fast))
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        let calls = recognizer.lock.withLock { $0 }
        #expect(calls.count == 2)
        #expect(calls.allSatisfy { !$0.isMain && !$0.overlapped && $0.queueLabel == "flash.image_text.background" })
        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == 2)
        #expect(answers.allSatisfy { $0.status == .read && $0.text == "BG" })
    }

    @Test func aDatalessOrMissingFileIsAnsweredNotReadUnopened() {
        struct FakeDiskStat: DiskStat {
            let entries: [String: DiskEntry]
            func lstat(_ path: String) -> DiskEntry? { entries[path] }
        }
        let imagesDir = URL(fileURLWithPath: "/tmp/flash-data/images", isDirectory: true)
        let datalessPath = "/tmp/flash-data/images/cloud.png"
        let missingPath = "/tmp/flash-data/images/missing.png"

        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: ["SHOULD NOT OPEN"]))
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            diskStat: FakeDiskStat(entries: [datalessPath: DiskEntry(isDataless: true)]),
            clipImagesDir: imagesDir
        )
        defer { coordinator.shutdown() }

        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .clip, requestID: 21, path: datalessPath, level: .fast))
        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .clip, requestID: 22, path: missingPath, level: .fast))
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        #expect(recognizer.lock.withLock { $0.isEmpty })
        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == 2)
        #expect(answers.allSatisfy { $0.status == .notRead && $0.text.isEmpty })
    }

    @Test func aScreenshotPathOutsideTheFeedIsNotRead() {
        struct LocalStat: DiskStat {
            func lstat(_ path: String) -> DiskEntry? { DiskEntry() }
        }
        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: ["NEVER"]))
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            diskStat: LocalStat(),
            isScreenshotAllowed: { $0 == "/tmp/shots/allowed.png" }
        )
        defer { coordinator.shutdown() }

        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .screenshot, requestID: 31, path: "/tmp/shots/other.png", level: .fast))
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        #expect(recognizer.lock.withLock { $0.isEmpty })
        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == 1)
        #expect(answers[0].requestID == 31)
        #expect(answers[0].status == .notRead)
    }

    @Test func aClipPathOutsideImagesIsNotRead() {
        struct LocalStat: DiskStat {
            func lstat(_ path: String) -> DiskEntry? { DiskEntry() }
        }
        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: ["NEVER"]))
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            diskStat: LocalStat(),
            clipImagesDir: URL(fileURLWithPath: "/tmp/flash-data/images", isDirectory: true)
        )
        defer { coordinator.shutdown() }

        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .clip, requestID: 41, path: "/tmp/flash-data/other/x.png", level: .fast))
        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .clip, requestID: 42, path: "/tmp/flash-data/images/../secret.png", level: .fast))
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        #expect(recognizer.lock.withLock { $0.isEmpty })
        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == 2)
        #expect(answers.allSatisfy { $0.status == .notRead })
    }

    @Test func aSymlinkOrNestedPathInsideImagesIsNotRead() throws {
        let scratch = Scratch("bg-lane-symlink")
        let imagesDir = scratch.url.appendingPathComponent("images", isDirectory: true)
        let subDir = imagesDir.appendingPathComponent("sub", isDirectory: true)
        try FileManager.default.createDirectory(at: subDir, withIntermediateDirectories: true)

        let outside = scratch.url.appendingPathComponent("outside.png")
        let nested = subDir.appendingPathComponent("nested.png")
        let direct = imagesDir.appendingPathComponent("direct.png")
        let png = Data([0x89, 0x50, 0x4E, 0x47])
        try png.write(to: outside)
        try png.write(to: nested)
        try png.write(to: direct)

        let symlinkFile = imagesDir.appendingPathComponent("escape.png")
        try FileManager.default.createSymbolicLink(at: symlinkFile, withDestinationURL: outside)
        let symlinkDir = imagesDir.appendingPathComponent("linkdir", isDirectory: true)
        try FileManager.default.createSymbolicLink(at: symlinkDir, withDestinationURL: scratch.url)

        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = FakeTextRecognizer(result: .read(lines: ["NEVER"]))
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            clipImagesDir: imagesDir
        )
        defer { coordinator.shutdown() }

        let candidates = [
            symlinkFile.path(percentEncoded: false),
            nested.path(percentEncoded: false),
            symlinkDir.appendingPathComponent("outside.png").path(percentEncoded: false),
            imagesDir.path(percentEncoded: false) + "/linkdir/../direct.png",
            direct.path(percentEncoded: false) + "/",
        ]
        for (offset, path) in candidates.enumerated() {
            coordinator.handleImageTextWanted(
                ImageTextRequest(purpose: .clip, requestID: UInt64(50 + offset), path: path, level: .fast))
        }
        for _ in candidates {
            #expect(done.wait(timeout: .now() + .seconds(5)) == .success)
        }

        #expect(recognizer.lock.withLock { $0.isEmpty })
        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == candidates.count)
        #expect(answers.allSatisfy { $0.status == .notRead && $0.text.isEmpty })
    }

    @Test func aSymlinkScreenshotAndBackgroundMaterializationPolicyAreGuarded() throws {
        let scratch = Scratch("bg-lane-screenshot-symlink")
        let imagesDir = scratch.url.appendingPathComponent("images", isDirectory: true)
        try FileManager.default.createDirectory(at: imagesDir, withIntermediateDirectories: true)
        let realClip = imagesDir.appendingPathComponent("real.png")
        let outside = scratch.url.appendingPathComponent("secret.png")
        let shotLink = scratch.url.appendingPathComponent("shot-link.png")
        let png = Data([0x89, 0x50, 0x4E, 0x47])
        try png.write(to: realClip)
        try png.write(to: outside)
        try FileManager.default.createSymbolicLink(at: shotLink, withDestinationURL: outside)

        final class PolicyCapturingRecognizer: TextRecognizing, @unchecked Sendable {
            let policies = Mutex<[(URL, Int32)]>([])
            func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText {
                let policy = getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
                policies.withLock { $0.append((url, policy)) }
                return .read(lines: ["OK"])
            }
        }

        let core = FakeCore()
        let done = DispatchSemaphore(value: 0)
        core.state.withLock {
            $0.imageTextResult = .success(.none)
            $0.onImageTextRecognized = { done.signal() }
        }
        let recognizer = PolicyCapturingRecognizer()
        let shotLinkPath = shotLink.path(percentEncoded: false)
        let coordinator = CaptureRunCoordinator(
            core: core,
            recognizer: recognizer,
            clipImagesDir: imagesDir,
            isScreenshotAllowed: { $0 == shotLinkPath }
        )
        defer { coordinator.shutdown() }

        coordinator.handleImageTextWanted(
            ImageTextRequest(purpose: .screenshot, requestID: 61, path: shotLinkPath, level: .fast))
        coordinator.handleImageTextWanted(
            ImageTextRequest(
                purpose: .clip,
                requestID: 62,
                path: realClip.path(percentEncoded: false),
                level: .fast
            ))
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)
        #expect(done.wait(timeout: .now() + .seconds(5)) == .success)

        let calls = recognizer.policies.withLock { $0 }
        #expect(calls.count == 1)
        #expect(calls[0].0.lastPathComponent == "real.png")
        #expect(calls[0].1 == IOPOL_MATERIALIZE_DATALESS_FILES_OFF)

        let answers = core.state.withLock { $0.imageTextAnswers }
        #expect(answers.count == 2)
        #expect(answers[0].requestID == 61 && answers[0].status == .notRead)
        #expect(answers[1].requestID == 62 && answers[1].status == .read && answers[1].text == "OK")
    }

    @Test func theClipboardPageWritesTheSwitch() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        #expect(!model.textInImages)

        model.setTextInImages(true)
        #expect(model.textInImages)
        #expect((try? core.setting("text_in_images.enabled")) == "true")

        model.setTextInImages(false)
        #expect(!model.textInImages)
        #expect((try? core.setting("text_in_images.enabled")) == "false")
    }
}
