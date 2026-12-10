import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Focus Dimmer")
@MainActor
struct FocusDimTests {
    @Test func clampStepPresetsAndStatusSummaryStayExact() {
        var model = FocusDimModel()
        #expect(!model.isEnabled)
        #expect(model.opacity == FocusDimMetrics.defaultOpacity)
        #expect(model.opacityPercent == 45)
        #expect(model.activePreset == .focus)
        #expect(model.statusSummary == "Off")

        // Clamp lower, upper, and non-finite inputs.
        #expect(FocusDimModel.clamp(0.01) == FocusDimMetrics.minOpacity)
        #expect(FocusDimModel.clamp(0.99) == FocusDimMetrics.maxOpacity)
        #expect(FocusDimModel.clamp(.nan) == FocusDimMetrics.defaultOpacity)
        #expect(FocusDimModel.clamp(.infinity) == FocusDimMetrics.defaultOpacity)

        // Step up and down without floating-point drift.
        model.toggle()
        #expect(model.statusSummary == "Focus Dim \u{00B7} 45%")
        model.stepUp()
        #expect(model.opacity == 0.55)
        #expect(model.opacityPercent == 55)
        #expect(model.activePreset == nil)

        for _ in 0..<10 {
            model.stepUp()
        }
        #expect(model.opacity == FocusDimMetrics.maxOpacity)
        #expect(model.opacityPercent == 80)

        for _ in 0..<10 {
            model.stepDown()
        }
        #expect(model.opacity == FocusDimMetrics.minOpacity)
        #expect(model.opacityPercent == 15)

        // Presets apply exact targets.
        model.applyPreset(.subtle)
        #expect(model.opacity == 0.25)
        #expect(model.activePreset == .subtle)
        #expect(model.statusSummary == "Focus Dim \u{00B7} 25%")

        model.applyPreset(.deep)
        #expect(model.opacity == 0.65)
        #expect(model.activePreset == .deep)
        #expect(model.statusSummary == "Focus Dim \u{00B7} 65%")

        model.applyPreset(.focus)
        #expect(model.opacity == 0.45)
        #expect(model.activePreset == .focus)
    }

    @Test func excludedBundleIDsPreventDimmingFlashAndExcludedApps() {
        var model = FocusDimModel(isEnabled: true)
        // Flash itself is excluded by default.
        #expect(model.isExcluded(bundleID: "app.flashlauncher.flash"))
        #expect(model.isExcluded(bundleID: "APP.FLASHLAUNCHER.FLASH"))
        #expect(!model.shouldDim(frontmostBundleID: "app.flashlauncher.flash"))

        // Normal app should dim when enabled.
        #expect(model.shouldDim(frontmostBundleID: "com.apple.Safari"))

        // Excluding an app pauses dimming for it; re-including restores dimming.
        model.exclude(bundleID: " com.apple.Safari ")
        #expect(model.isExcluded(bundleID: "com.apple.Safari"))
        #expect(!model.shouldDim(frontmostBundleID: "com.apple.Safari"))

        model.include(bundleID: "COM.APPLE.SAFARI")
        #expect(model.shouldDim(frontmostBundleID: "com.apple.Safari"))

        // Disabled model never dims regardless of app.
        model.setEnabled(false)
        #expect(!model.shouldDim(frontmostBundleID: "com.apple.Safari"))
    }

    @Test func controllerReconcilesMultiScreenHandlesExclusionAndClosesOnDisable() throws {
        let workspaceCenter = NotificationCenter()
        let appCenter = NotificationCenter()

        var screens: [FocusDimController.ScreenDescriptor] = [
            .init(id: "main", frame: NSRect(x: 0, y: 0, width: 1440, height: 900)),
            .init(id: "ext", frame: NSRect(x: 1440, y: 0, width: 1920, height: 1080)),
        ]
        var frontApp: (bundleID: String?, pid: pid_t?) = ("com.apple.Xcode", 4242)
        var createdSurfaces: [RecordingFocusDimSurface] = []
        var visibilityEvents: [(Bool, Int)] = []

        let controller = FocusDimController(
            surfaceFactory: { frame in
                let surface = RecordingFocusDimSurface(frame: frame)
                createdSurfaces.append(surface)
                return surface
            },
            screensProvider: { screens },
            frontmostAppProvider: { frontApp },
            frontWindowNumberProvider: { pid, frame in
                pid == 4242 && frame.origin.x == 0 ? 777 : nil
            },
            workspaceCenter: workspaceCenter,
            appCenter: appCenter
        )
        controller.onVisibilityChange = { dimmed, count in
            visibilityEvents.append((dimmed, count))
        }

        // Zero surfaces allocated before enable().
        #expect(controller.surfaces.isEmpty)
        #expect(createdSurfaces.isEmpty)
        #expect(!controller.isEnabled)

        controller.enable(animated: false)
        #expect(controller.isEnabled)
        #expect(controller.isCurrentlyDimming)
        #expect(controller.surfaces.count == 2)
        #expect(controller.surfaces["main"]?.isShown == true)
        #expect(controller.surfaces["main"]?.currentOpacity == CGFloat(FocusDimMetrics.defaultOpacity))
        #expect(controller.surfaces["main"]?.orderedBelowWindowNumber == 777)
        #expect(controller.surfaces["ext"]?.isShown == true)
        #expect(controller.surfaces["ext"]?.orderedBelowWindowNumber == nil)
        #expect(visibilityEvents.last?.0 == true)
        #expect(visibilityEvents.last?.1 == 2)

        // Switching to excluded Flash pauses dimming while keeping controller enabled.
        frontApp = ("app.flashlauncher.flash", 999)
        controller.refresh(animated: false)
        #expect(controller.isEnabled)
        #expect(!controller.isCurrentlyDimming)
        #expect(controller.surfaces["main"]?.isShown == false)
        #expect(controller.surfaces["ext"]?.isShown == false)

        // Switching back to a normal app resumes dimming with updated preset opacity.
        frontApp = ("com.apple.TextEdit", 5150)
        controller.applyPreset(.deep, animated: false)
        #expect(controller.isCurrentlyDimming)
        #expect(controller.surfaces["main"]?.isShown == true)
        #expect(controller.surfaces["main"]?.currentOpacity == CGFloat(FocusDimMetrics.deepOpacity))

        // Unplugging the external display closes and removes its surface; resizing main updates frame.
        let extSurface = try #require(controller.surfaces["ext"] as? RecordingFocusDimSurface)
        screens = [.init(id: "main", frame: NSRect(x: 0, y: 0, width: 1728, height: 1117))]
        controller.refresh(animated: false)
        #expect(controller.surfaces.count == 1)
        #expect(extSurface.closeCount == 1)
        #expect(controller.surfaces["main"]?.surfaceFrame == NSRect(x: 0, y: 0, width: 1728, height: 1117))

        // Disabling immediately closes all remaining surfaces.
        let mainSurface = try #require(controller.surfaces["main"] as? RecordingFocusDimSurface)
        controller.disable()
        #expect(!controller.isEnabled)
        #expect(!controller.isCurrentlyDimming)
        #expect(controller.surfaces.isEmpty)
        #expect(mainSurface.closeCount == 1)
    }

    @Test func focusDimPanelConfiguresClickThroughNormalLevelAttributes() {
        let panel = FocusDimPanel(contentRect: NSRect(x: 0, y: 0, width: 800, height: 600))
        #expect(panel.ignoresMouseEvents)
        #expect(panel.level == .normal)
        #expect(!panel.isFloatingPanel)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(!panel.hasShadow)
        #expect(!panel.isOpaque)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.stationary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))
        #expect(panel.alphaValue == 0)
        panel.closeImmediately()
        #expect(!panel.isShown)
    }

    @Test func appDelegateWiresFocusDimMenuCommandsAndShutdownCleanup() throws {
        let scratch = Scratch("focus-dim-delegate")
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

        let dimmer = try #require(delegate.focusDim)
        dimmer.screensProvider = {
            [.init(id: "test-screen", frame: NSRect(x: 0, y: 0, width: 1440, height: 900))]
        }
        dimmer.frontmostAppProvider = { ("com.apple.Safari", 100) }
        dimmer.frontWindowNumberProvider = { _, _ in 55 }

        #expect(!dimmer.isEnabled)
        #expect(!delegate.model.isFocusDimEnabled)
        #expect(delegate.model.focusDimSummary == "Off")

        // Toggle via flash command "focus_dim".
        delegate.runFlashCommand("focus_dim")
        #expect(dimmer.isEnabled)
        #expect(delegate.model.isFocusDimEnabled)
        #expect(delegate.model.focusDimSummary == "Focus Dim \u{00B7} 45%")

        // Step up and apply preset via menuActions.
        delegate.menuActions.stepFocusDim(true)
        #expect(delegate.model.focusDimSummary == "Focus Dim \u{00B7} 55%")

        delegate.menuActions.applyFocusDimPreset(.subtle)
        #expect(delegate.model.focusDimSummary == "Focus Dim \u{00B7} 25%")

        delegate.menuActions.toggleFocusDim()
        #expect(!dimmer.isEnabled)
        #expect(!delegate.model.isFocusDimEnabled)
        #expect(delegate.model.focusDimSummary == "Off")

        // Enabling then shutting down immediately clears surfaces and resets model.
        delegate.menuActions.applyFocusDimPreset(.deep)
        #expect(dimmer.isEnabled)
        #expect(dimmer.surfaces.count == 1)

        delegate.shutdown()
        #expect(delegate.focusDim == nil)
        #expect(!delegate.model.isFocusDimEnabled)
        #expect(delegate.model.focusDimSummary == "Off")
        #expect(dimmer.surfaces.isEmpty)
    }
}
