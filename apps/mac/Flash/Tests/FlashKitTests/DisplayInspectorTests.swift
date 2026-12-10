import AppKit
import CoreGraphics
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class StubDisplayWindowAccess: WindowAccess, @unchecked Sendable {
    var trusted: Bool
    var activeHandle: WindowHandle?
    var activeFrame: WindowRect
    var lastSetFrame: WindowRect?
    var setFrameResult: Result<Void, WindowAccessError> = .success(())

    init(
        trusted: Bool = true,
        activeHandle: WindowHandle? = nil,
        activeFrame: WindowRect = WindowRect(x: 100, y: 100, width: 900, height: 600)
    ) {
        self.trusted = trusted
        self.activeHandle = activeHandle
        self.activeFrame = activeFrame
    }

    func isTrusted() -> Bool { trusted }

    func frontWindow(pid: pid_t, ownPID: pid_t, readTitle: Bool) -> Result<WindowHandle, WindowAccessError> {
        guard trusted else { return .failure(.apiDisabled) }
        guard pid > 0, pid != ownPID, let handle = activeHandle else { return .failure(.noWindow) }
        return .success(handle)
    }

    func readFrame(of window: WindowHandle) -> Result<WindowRect, WindowAccessError> {
        guard trusted else { return .failure(.apiDisabled) }
        return .success(activeFrame)
    }

    func setFrame(_ target: WindowRect, on window: WindowHandle) -> Result<Void, WindowAccessError> {
        guard trusted else { return .failure(.apiDisabled) }
        lastSetFrame = target
        if case .success = setFrameResult {
            activeFrame = target
        }
        return setFrameResult
    }

    func standardWindows(pid: pid_t, readTitles: Bool) -> [WindowHandle] { [] }
    func minimize(_ window: WindowHandle) -> Bool { false }
    func token(for window: WindowHandle) -> UInt64 { window.fakeID }
}

@Suite("Multi-Monitor Display Inspector & Window Teleport")
@MainActor
struct DisplayInspectorTests {
    private func sampleDisplays() -> [DisplayInfo] {
        let rightPortrait = DisplayInfo(
            index: 99,
            displayID: 30,
            name: "Dell U2723QE Portrait",
            pixelWidth: 1440,
            pixelHeight: 2560,
            scalePercent: 100,
            refreshHz: 60,
            isPrimary: false,
            orientation: .portrait,
            frame: CGRect(x: 1512, y: -300, width: 1440, height: 2560),
            visibleFrame: CGRect(x: 1512, y: -275, width: 1440, height: 2535)
        )
        let leftNegative = DisplayInfo(
            index: 88,
            displayID: 20,
            name: "LG UltraWide Left",
            pixelWidth: 3440,
            pixelHeight: 1440,
            scalePercent: 100,
            refreshHz: 144,
            isPrimary: false,
            orientation: .landscape,
            frame: CGRect(x: -1920, y: -120, width: 1920, height: 1080),
            visibleFrame: CGRect(x: -1920, y: -95, width: 1920, height: 1015)
        )
        let primaryMacBook = DisplayInfo(
            index: 77,
            displayID: 10,
            name: "Built-in Retina Display",
            pixelWidth: 3024,
            pixelHeight: 1964,
            scalePercent: 200,
            refreshHz: 120,
            isPrimary: true,
            orientation: .landscape,
            frame: CGRect(x: 0, y: 0, width: 1512, height: 982),
            visibleFrame: CGRect(x: 0, y: 37, width: 1512, height: 875)
        )
        return [rightPortrait, leftNegative, primaryMacBook]
    }

    @Test func gcdAspectRatiosAndScalePercentCalculations() {
        #expect(DisplayInspectorModel.computeAspectRatio(width: 1920, height: 1080) == "16:9")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 2560, height: 1440) == "16:9")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 3840, height: 2160) == "16:9")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 2560, height: 1600) == "16:10")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 3024, height: 1964) == "16:10")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 3440, height: 1440) == "21:9")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 2560, height: 1080) == "21:9")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 3000, height: 2000) == "3:2")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 1024, height: 768) == "4:3")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 1440, height: 2560) == "9:16")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 0, height: 1080) == "0:0")
        #expect(DisplayInspectorModel.computeAspectRatio(width: 1920, height: -1) == "0:0")

        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: 2.0) == 200)
        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: 1.0) == 100)
        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: 1.5) == 150)
        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: 0.0) == 100)
        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: CGFloat.nan) == 100)
        #expect(DisplayInspectorModel.computeScalePercent(backingScaleFactor: CGFloat.infinity) == 100)

        #expect(DisplayOrientation.from(width: 3024, height: 1964) == .landscape)
        #expect(DisplayOrientation.from(width: 1440, height: 2560) == .portrait)
    }

    @Test func primaryFirstSortingSummaryLinesAndTechnicalReport() {
        let sorted = DisplayInspectorModel.sortDisplays(sampleDisplays())
        #expect(sorted.count == 3)
        #expect(sorted[0].isPrimary)
        #expect(sorted[0].index == 1)
        #expect(sorted[1].index == 2)
        #expect(sorted[1].frame.minX == -1920)
        #expect(sorted[2].index == 3)
        #expect(sorted[2].frame.minX == 1512)

        let primaryLine = DisplayInspectorModel.formatDisplayLine(sorted[0])
        #expect(primaryLine == "Display 1 (Primary) \u{00B7} 3024x1964 \u{00B7} 16:10 \u{00B7} 120 Hz \u{00B7} 200%")

        let secondLine = DisplayInspectorModel.formatDisplayLine(sorted[1])
        #expect(secondLine == "Display 2 \u{00B7} 3440x1440 \u{00B7} 21:9 \u{00B7} 144 Hz \u{00B7} 100%")

        let noHzDisplay = DisplayInfo(
            index: 4,
            name: "Virtual Display",
            pixelWidth: 1920,
            pixelHeight: 1080,
            scalePercent: 100,
            refreshHz: 0,
            isPrimary: false,
            orientation: .landscape,
            frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 0, y: 25, width: 1920, height: 1055)
        )
        #expect(
            DisplayInspectorModel.formatDisplayLine(noHzDisplay)
                == "Display 4 \u{00B7} 1920x1080 \u{00B7} 16:9 \u{00B7} -- Hz \u{00B7} 100%"
        )

        let report = DisplayInspectorModel.formatTechnicalReport(sorted)
        #expect(report.contains("Flash Display Inspector Report (3 display(s))"))
        #expect(report.contains(primaryLine))
        #expect(report.contains("Name: Built-in Retina Display"))
        #expect(report.contains("Orientation: Portrait"))
        #expect(report.contains("Frame: (-1920, -120, 1920x1080)"))
        #expect(report.contains("Visible: (-1920, -95, 1920x1015)"))
    }

    @Test func nextDisplayIndexWrapsAroundAndCentersSafelyOnNegativeCoordinates() throws {
        let sorted = DisplayInspectorModel.sortDisplays(sampleDisplays())

        // Window on Display 1 (Primary) -> moves to Display 2 (left negative coordinates).
        let winOnPrimary = CGRect(x: 200, y: 120, width: 1000, height: 700)
        #expect(DisplayInspectorModel.findContainingDisplayIndex(displays: sorted, windowFrame: winOnPrimary) == 0)
        #expect(DisplayInspectorModel.nextDisplayIndex(displays: sorted, windowFrame: winOnPrimary) == 1)

        let step1 = try #require(
            DisplayInspectorModel.computeNextDisplayTarget(displays: sorted, windowFrame: winOnPrimary)
        )
        #expect(step1.targetDisplay.index == 2)
        // Centered inside (-1920, -95, 1920, 1015): x = -1920 + 460 = -1460, y = -95 + 157.5 -> 63
        #expect(step1.targetBounds.origin.x == -1460)
        #expect(step1.targetBounds.origin.y == 63)
        #expect(step1.targetBounds.width == 1000)
        #expect(step1.targetBounds.height == 700)

        // From Display 2 -> Display 3.
        #expect(DisplayInspectorModel.nextDisplayIndex(displays: sorted, windowFrame: step1.targetBounds) == 2)

        // From Display 3 -> wraps around back to Display 1 (index 0).
        let winOnThird = CGRect(x: 1600, y: 0, width: 800, height: 600)
        #expect(DisplayInspectorModel.nextDisplayIndex(displays: sorted, windowFrame: winOnThird) == 0)

        // Oversized window clamps strictly within negative secondary visibleFrame.
        let oversized = CGRect(x: 0, y: 0, width: 3200, height: 1800)
        let negativeVisible = CGRect(x: -1920, y: -95, width: 1920, height: 1015)
        let clamped = DisplayInspectorModel.computeCenteredBounds(
            windowFrame: oversized,
            targetVisibleFrame: negativeVisible
        )
        #expect(clamped.origin.x == -1920)
        #expect(clamped.origin.y == -95)
        #expect(clamped.width == 1920)
        #expect(clamped.height == 1015)

        // Zero-sized window falls back to half visibleFrame and respects minimum bounds.
        let zeroWin = CGRect(x: 0, y: 0, width: 0, height: 0)
        let centeredDefault = DisplayInspectorModel.computeCenteredBounds(
            windowFrame: zeroWin,
            targetVisibleFrame: negativeVisible
        )
        #expect(centeredDefault.width == 960)
        #expect(centeredDefault.height == 508)
        #expect(centeredDefault.minX >= negativeVisible.minX)
        #expect(centeredDefault.maxX <= negativeVisible.maxX)

        // Empty displays list yields nil.
        #expect(DisplayInspectorModel.nextDisplayIndex(displays: [], windowFrame: winOnPrimary) == nil)
        #expect(DisplayInspectorModel.computeNextDisplayTarget(displays: [], windowFrame: winOnPrimary) == nil)
    }

    @Test func controllerTeleportCenterCopyAndPrivacySafeLogging() {
        let driver = RecordingDisplayInspectorDriver(
            stubDisplays: sampleDisplays(),
            stubActiveWindow: .window(
                DisplayWindowTarget(token: 42, frame: CGRect(x: 200, y: 120, width: 900, height: 600))
            )
        )
        let log = RecordingLogSink()
        var copied: [String] = []
        var statuses: [String] = []

        let controller = DisplayInspectorController(
            driver: driver,
            copyText: { copied.append($0) },
            log: log
        )
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isShown)
        #expect(controller.toggle())
        #expect(controller.isShown)
        #expect(controller.model.displays.count == 3)
        #expect(controller.summaryText == "3 Displays")

        // Teleport active window from Primary (1) to negative left display (2).
        let moveOutcome = controller.teleportActiveToNextDisplay()
        #expect(moveOutcome.isSuccess)
        if case .moved(let targetIndex, let bounds) = moveOutcome {
            #expect(targetIndex == 2)
            #expect(bounds.minX < 0)
        } else {
            Issue.record("Expected .moved outcome")
        }
        #expect(driver.moveCalls.count == 1)

        // Center explicitly on Display 3 via HUD callback.
        driver.onCenterOnDisplay?(3)
        #expect(driver.moveCalls.count == 2)
        #expect(driver.moveCalls.last?.bounds.minX ?? 0 >= 1512)

        // Non-existent display index reports cleanly without moving.
        let missingDisplay = controller.centerActiveOnDisplay(9)
        #expect(missingDisplay == .displayNotFound(9))

        // Missing accessibility returns status cleanly without throwing or moving.
        driver.stubActiveWindow = .missingAccessibility
        #expect(controller.teleportActiveToNextDisplay() == .missingAccessibility)

        // Copy technical report to clipboard.
        let report = controller.copySpecs()
        #expect(copied.last == report)
        #expect(report.contains("Built-in Retina Display"))
        #expect(!statuses.isEmpty)

        // Privacy rule: display names must never appear in logs.
        for line in log.lines {
            #expect(!line.contains("Built-in Retina Display"))
            #expect(!line.contains("LG UltraWide Left"))
            #expect(!line.contains("Dell U2723QE Portrait"))
        }

        // Toggle off hides cleanly.
        #expect(!controller.toggle())
        #expect(!controller.isShown)
    }

    @Test func liveOverlayPanelPropertiesLazyCreationAndUntrustedWindowAccess() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let fakeHandle = WindowHandle(element: nil, fakeID: 7, pid: 555)
        let access = StubDisplayWindowAccess(
            trusted: false,
            activeHandle: fakeHandle,
            activeFrame: WindowRect(x: 100, y: 100, width: 800, height: 600)
        )
        let driver = LiveDisplayInspectorDriver(
            screenFrameProvider: { visible },
            displaysProvider: { self.sampleDisplays() },
            windowAccess: access,
            frontPIDProvider: { 555 },
            ownPID: 1,
            ordersOnScreen: false
        )
        defer { driver.hide() }

        #expect(driver.panel == nil)
        #expect(!driver.isShown)

        // Untrusted AX access silently reports .missingAccessibility without prompting.
        if case .missingAccessibility = driver.activeWindow() {
            // Expected.
        } else {
            Issue.record("Expected .missingAccessibility when WindowAccess is untrusted")
        }

        // Trusted AX access reads and moves active window through WindowAccess seam.
        access.trusted = true
        let lookup = driver.activeWindow()
        guard case .window(let target) = lookup else {
            Issue.record("Expected active window when trusted")
            return
        }
        let targetBounds = CGRect(x: -1400, y: 50, width: 800, height: 600)
        #expect(driver.moveWindow(target, to: targetBounds))
        #expect(access.lastSetFrame == WindowRect(x: -1400, y: 50, width: 800, height: 600))

        // Show lazy HUD panel and verify non-activating floating NSPanel properties.
        let model = DisplayInspectorModel(displays: sampleDisplays())
        driver.show(snapshot: model.snapshot(isShown: true))
        let panel = try #require(driver.panel)
        #expect(driver.isShown)
        #expect(panel.renderedCardCount == 3)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        let centeredHud = DisplayInspectorModel.hudFrame(in: visible)
        #expect(centeredHud.width == DisplayInspectorMetrics.hudWidth)
        #expect(centeredHud.height == DisplayInspectorMetrics.hudHeight)
        #expect(centeredHud.origin.x == ((visible.width - centeredHud.width) / 2).rounded())
        #expect(centeredHud.origin.y == ((visible.height - centeredHud.height) / 2).rounded())

        driver.hide()
        #expect(!driver.isShown)
    }

    @Test func appDelegateWiresDisplayInspectorCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("display-inspector-delegate")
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

        let inspector = try #require(delegate.displayInspector)
        #expect(!inspector.isShown)
        #expect(!delegate.model.isDisplayInspectorVisible)

        // Toggle HUD via Flash command.
        delegate.runFlashCommand("display_inspector")
        #expect(inspector.isShown)
        #expect(delegate.model.isDisplayInspectorVisible)

        // Next-display and copy-specs commands run cleanly in record mode.
        delegate.runFlashCommand("display_next_window")
        delegate.runFlashCommand("display_copy_specs")

        // Menu action toggles HUD back off.
        delegate.menuActions.toggleDisplayInspector()
        #expect(!inspector.isShown)
        #expect(!delegate.model.isDisplayInspectorVisible)

        // Reopen then verify shutdown cleans up references and hides HUD.
        delegate.menuActions.toggleDisplayInspector()
        #expect(inspector.isShown)
        delegate.shutdown()
        #expect(delegate.displayInspector == nil)
        #expect(!delegate.model.isDisplayInspectorVisible)
        #expect(!inspector.isShown)
    }
}
