import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Quick Camera Mirror Pre-Meeting HUD")
@MainActor
struct CameraMirrorTests {
    @Test func shapeSizeGeometryMirroringAndRingLightState() {
        #expect(CameraMirrorSize.compact.frameSize == CGSize(width: 240, height: 240))
        #expect(CameraMirrorSize.medium.frameSize == CGSize(width: 320, height: 320))
        #expect(CameraMirrorSize.wide.frameSize == CGSize(width: 400, height: 260))

        // Circle mode constrains wide to a centered 260x260 circle with radius 130.
        let wideCircle = CameraMirrorModel.resolvedFrameSize(size: .wide, shape: .circle)
        #expect(wideCircle == CGSize(width: 260, height: 260))
        #expect(CameraMirrorModel.cornerRadius(for: wideCircle, shape: .circle) == 130)
        #expect(
            CameraMirrorModel.cornerRadius(for: CameraMirrorSize.medium.frameSize, shape: .roundedRect)
                == CameraMirrorMetrics.roundedRectCornerRadius
        )

        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let docked = CameraMirrorModel.topCenterFrame(in: visible, size: .medium, shape: .roundedRect)
        #expect(docked.origin.x == ((visible.width - 320) / 2).rounded())
        #expect(docked.origin.y == visible.maxY - 320 - CameraMirrorMetrics.screenMargin)

        let model = CameraMirrorModel()
        #expect(model.isMirrored)
        #expect(model.shape == .roundedRect)
        #expect(model.size == .medium)
        #expect(!model.isRingLightOn)

        #expect(!model.toggleMirror())
        #expect(model.toggleMirror())
        #expect(model.toggleShape() == .circle)
        #expect(model.toggleShape() == .roundedRect)
        #expect(model.cycleSize() == .wide)
        #expect(model.cycleSize() == .compact)
        #expect(model.cycleSize() == .medium)
        #expect(model.toggleRingLight())
    }

    @Test func permissionFlowsImmediateStopOnHideAndPrivacySafeLogging() {
        let rec = RecordingCameraMirrorDriver()
        let log = RecordingLogSink()
        let controller = CameraMirrorController(driver: rec, log: log)

        // Zero session while hidden.
        #expect(!controller.isShown)
        #expect(!controller.isSessionRunning)
        #expect(rec.startSessionCount == 0)

        // 1. Authorized -> starts session immediately, hide stops session immediately.
        rec.seededPermission = .authorized
        #expect(controller.toggle())
        #expect(controller.isShown)
        #expect(controller.isSessionRunning)
        #expect(controller.model.state == .running)
        #expect(rec.lastMirrored == true)

        _ = controller.toggleMirror()
        #expect(rec.lastMirrored == false)
        _ = controller.toggleRingLight()
        #expect(controller.model.isRingLightOn)

        #expect(!controller.toggle())
        #expect(!controller.isShown)
        #expect(!controller.isSessionRunning)
        #expect(controller.model.state == .idle)
        #expect(rec.stopSessionCount >= 1)

        // 2. Denied -> shows permissionRequired with settings button, never starts session.
        let startsBeforeDenied = rec.startSessionCount
        rec.seededPermission = .denied
        controller.show()
        #expect(controller.model.state == .permissionRequired)
        #expect(!controller.isSessionRunning)
        #expect(rec.startSessionCount == startsBeforeDenied)
        #expect(rec.lastSnapshot?.showsSettingsButton == true)
        controller.openCameraSettings()
        #expect(rec.openSettingsCount == 1)
        controller.hide()

        // 3. Not determined -> requests access and starts on grant.
        rec.seededPermission = .notDetermined
        rec.grantOnRequest = true
        controller.show()
        #expect(controller.model.state == .running)
        #expect(controller.isSessionRunning)
        controller.hide()

        // 4. Unavailable -> shows noCamera state cleanly.
        rec.seededPermission = .unavailable
        controller.show()
        #expect(controller.model.state == .noCamera)
        #expect(!controller.isSessionRunning)
        controller.hide()

        // Verify privacy-safe log structure.
        #expect(
            log.lines.contains {
                $0.contains("camera_mirror")
                    && $0.contains("state=running")
                    && $0.contains("ringLight=1")
            }
        )
    }

    @Test func livePanelZeroWindowWhileHiddenEscDismissAndProperties() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveCameraMirrorDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemCamera: false
        )
        defer { liveDriver.tearDown() }

        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isSessionRunning)

        let model = CameraMirrorModel()
        model.setState(.noCamera)
        _ = model.toggleRingLight()
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedStatusTitle == "No Camera Found")
        #expect(panel.isRingLightRendered)
        #expect(panel.isFloatingPanel)
        #expect(panel.canBecomeKey)
        #expect(!panel.becomesKeyOnlyIfNeeded)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Esc (`cancelOperation` and `performKeyEquivalent`) invokes close callback cleanly.
        var closeCount = 0
        panel.onClose = { closeCount += 1 }
        panel.cancelOperation(nil)
        #expect(closeCount == 1)

        let escEvent = try #require(
            NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: [],
                timestamp: 0,
                windowNumber: panel.windowNumber,
                context: nil,
                characters: "\u{1B}",
                charactersIgnoringModifiers: "\u{1B}",
                isARepeat: false,
                keyCode: CameraMirrorMetrics.escapeKeyCode
            )
        )
        #expect(panel.performKeyEquivalent(with: escEvent))
        #expect(closeCount == 2)

        // Hiding destroys panel and ensures session is stopped.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isSessionRunning)
    }

    @Test func appDelegateWiresCameraMirrorCommandsMenuAndShutdownStop() throws {
        let scratch = Scratch("camera-mirror-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let mirror = try #require(delegate.cameraMirror)
        #expect(!mirror.isShown)
        #expect(!mirror.isSessionRunning)
        #expect(!delegate.model.isCameraMirrorVisible)

        // Toggle via Flash command.
        delegate.runFlashCommand("camera_mirror")
        #expect(mirror.isShown)
        #expect(mirror.isSessionRunning)
        #expect(delegate.model.isCameraMirrorVisible)

        // Toggle ring light via Flash command.
        delegate.runFlashCommand("camera_mirror_ring")
        #expect(mirror.model.isRingLightOn)
        #expect(delegate.model.isCameraMirrorRingLightOn)

        // Shutdown unconditionally stops capture session and clears references.
        delegate.shutdown()
        #expect(delegate.cameraMirror == nil)
        #expect(!mirror.isSessionRunning)
        #expect(!delegate.model.isCameraMirrorVisible)
        #expect(!delegate.model.isCameraMirrorRingLightOn)
    }
}
