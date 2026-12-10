import AppKit
import Carbon.HIToolbox
import Foundation
import Testing

@testable import FlashKit

@Suite("Custom Snap Zones")
@MainActor
struct SnapZonesTests {
    @Test func zoneNormalizationClampsBoundsAndNonFiniteInputs() {
        // Negative origin and oversized dimensions clamp safely inside [0, 1].
        let overflow = SnapZone(id: "z1", name: "  Wide  ", x: -0.5, y: -0.2, width: 1.8, height: 2.0)
        #expect(overflow.name == "Wide")
        #expect(overflow.x == 0.0)
        #expect(overflow.y == 0.0)
        #expect(overflow.width == 1.0)
        #expect(overflow.height == 1.0)

        // Too-small sizes clamp up to minZoneFraction, and origins pull back to fit inside the unit square.
        let tinyCorner = SnapZone(id: "z2", name: "Tiny", x: 0.97, y: 0.98, width: 0.02, height: 0.01)
        #expect(tinyCorner.width == SnapZonesMetrics.minZoneFraction)
        #expect(tinyCorner.height == SnapZonesMetrics.minZoneFraction)
        #expect(abs(tinyCorner.x - 0.90) < 0.0001)
        #expect(abs(tinyCorner.y - 0.90) < 0.0001)
        #expect(tinyCorner.x + tinyCorner.width <= 1.0 + 0.0001)
        #expect(tinyCorner.y + tinyCorner.height <= 1.0 + 0.0001)

        // Non-finite numbers fall back safely.
        let nonFinite = SnapZone(id: "z3", name: "NaN", x: .nan, y: .infinity, width: .nan, height: -.infinity)
        #expect(nonFinite.x == 0.0)
        #expect(nonFinite.y == 0.0)
        #expect(nonFinite.width == SnapZonesMetrics.minZoneFraction)
        #expect(nonFinite.height == SnapZonesMetrics.minZoneFraction)
    }

    @Test func screenProjectionRespectsGapsVisibleFrameOffsetsAndNeverOverflows() {
        // Standard 1440x900 display with 40 pt bottom dock and 24 pt top menu bar -> visible y=40, h=836.
        let visible = CGRect(x: 0, y: 40, width: 1440, height: 836)
        let left60 = SnapZonesModel.builtInZones[0]
        let right40 = SnapZonesModel.builtInZones[1]

        let leftRect = left60.targetFrame(in: visible, gap: 10)
        let rightRect = right40.targetFrame(in: visible, gap: 10)

        // Outer margins are 10 pt, inner split gap between Left 60% and Right 40% is exactly 10 pt.
        #expect(leftRect.minX == 10)
        #expect(rightRect.maxX == 1430)
        #expect(rightRect.minX - leftRect.maxX == 10)
        #expect(leftRect.minY == 50)
        #expect(leftRect.maxY == 866)
        #expect(visible.contains(leftRect))
        #expect(visible.contains(rightRect))

        // Top-Right PiP 30% sits near the top-right corner in AppKit coordinates (high maxY).
        let pip = SnapZonesModel.builtInZones[5]
        let pipRect = pip.targetFrame(in: visible, gap: 10)
        #expect(pipRect.maxX == 1430)
        #expect(pipRect.maxY == 866)
        #expect(pipRect.minY > visible.midY)
        #expect(visible.contains(pipRect))

        // Every built-in zone fits cleanly on an ultrawide display with non-zero origin and huge gap.
        let ultrawide = CGRect(x: 1440, y: 0, width: 3440, height: 1415)
        for zone in SnapZonesModel.builtInZones {
            let projected = zone.targetFrame(in: ultrawide, gap: 16)
            #expect(ultrawide.contains(projected), "zone \(zone.id) overflowed ultrawide visibleFrame")
            #expect(projected.width >= 1)
            #expect(projected.height >= 1)
        }

        // Tiny display never produces negative or zero dimensions.
        let tiny = CGRect(x: 0, y: 0, width: 12, height: 12)
        let tinyProjected = pip.targetFrame(in: tiny, gap: 40)
        #expect(tiny.contains(tinyProjected))
        #expect(tinyProjected.width >= 1)
        #expect(tinyProjected.height >= 1)
    }

    @Test func customZoneCrudLimitsAndJsonRoundTripWorkCleanly() throws {
        var model = SnapZonesModel()
        #expect(model.allZones.count == 7)
        #expect(model.customZones.isEmpty)

        // Add, update, and verify 1..9 shortcut slots (slots 1..7 built-in, 8..9 custom).
        let addedResult = model.addCustomZone(
            id: "custom.code", name: "Code Column", x: 0.10, y: 0.0, width: 0.55, height: 1.0)
        let added = try #require(addedResult)
        #expect(!added.isBuiltIn)
        #expect(model.allZones.count == 8)
        #expect(model.zone(forShortcut: 8)?.id == "custom.code")
        #expect(model.shortcutDigit(forZoneID: "custom.code") == 8)

        let updatedResult = model.updateCustomZone(
            id: "custom.code", name: "Editor 65%", x: 0.05, y: 0.05, width: 0.65, height: 0.90)
        let updated = try #require(updatedResult)
        #expect(updated.name == "Editor 65%")
        #expect(updated.width == 0.65)

        // Built-in zones cannot be overwritten or deleted.
        let deleteBuiltIn = model.deleteCustomZone(id: "builtin.left_60")
        let updateBuiltIn = model.updateCustomZone(
            id: "builtin.left_60", name: "Hack", x: 0, y: 0, width: 0.5, height: 0.5)
        let addBlank = model.addCustomZone(name: "   ", x: 0, y: 0, width: 0.5, height: 0.5)
        #expect(deleteBuiltIn == false)
        #expect(updateBuiltIn == nil)
        #expect(addBlank == nil)

        // JSON round-trip via both encode/decode and KeyValueSnapZonesStorage.
        let jsonData = try model.encodeCustomZonesJSON()
        let decoded = try SnapZonesModel.decodeCustomZonesJSON(jsonData)
        #expect(decoded == model.customZones)

        let kvStore = MemoryStore()
        let kvStorage = KeyValueSnapZonesStorage(store: kvStore)
        kvStorage.saveCustomZones(model.customZones)
        #expect(kvStorage.loadCustomZones() == model.customZones)

        // Enforce 24-zone custom limit.
        for index in 1..<SnapZonesMetrics.maxCustomZones {
            let item = model.addCustomZone(
                id: "custom.z\(index)", name: "Zone \(index)", x: 0, y: 0, width: 0.5, height: 0.5)
            #expect(item != nil)
        }
        #expect(model.customZones.count == SnapZonesMetrics.maxCustomZones)
        let overflowZone = model.addCustomZone(name: "Overflow", x: 0, y: 0, width: 0.5, height: 0.5)
        #expect(overflowZone == nil)
        #expect(model.zone(forShortcut: 9)?.id == "custom.z1")
        #expect(model.zone(forShortcut: 10) == nil)

        // Delete & reset.
        let deletedCode = model.deleteCustomZone(id: "custom.code")
        #expect(deletedCode)
        #expect(model.customZones.count == SnapZonesMetrics.maxCustomZones - 1)
        model.resetCustomZones()
        #expect(model.customZones.isEmpty)
        #expect(model.allZones.count == 7)
    }

    @Test func controllerAndOverlayHandleShortcutsClickingAndMockApplier() throws {
        let storage = InMemorySnapZonesStorage()
        let applier = RecordingSnapZonesApplier()
        let visible = CGRect(x: 0, y: 0, width: 1440, height: 900)
        var presentedCount = 0
        var dismissedCount = 0
        var statuses: [String] = []

        let controller = SnapZonesController(
            storage: storage,
            applier: applier,
            ownPID: 100,
            presentPanel: { _ in presentedCount += 1 },
            dismissPanel: { _ in dismissedCount += 1 },
            displayProvider: { .init(visibleFrame: visible, primaryScreenMaxY: 900) },
            frontPIDProvider: { 4242 }
        )
        controller.onStatus = { statuses.append($0) }

        // Zero panel allocation while idle.
        #expect(controller.panel == nil)
        #expect(!controller.isActive)

        // Show overlay, verify shortcut '1' snaps to Left 60% on PID 4242 and dismisses.
        controller.show()
        #expect(controller.isActive)
        #expect(presentedCount == 1)
        #expect(controller.lastCapturedPID == 4242)

        let panel = try #require(controller.panel)
        let digitEvent = try #require(
            NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: [],
                timestamp: 0,
                windowNumber: 0,
                context: nil,
                characters: "1",
                charactersIgnoringModifiers: "1",
                isARepeat: false,
                keyCode: UInt16(kVK_ANSI_1)
            )
        )
        #expect(panel.handleShortcut(digitEvent))
        #expect(!controller.isActive)
        #expect(dismissedCount == 1)
        #expect(applier.calls.count == 1)
        #expect(applier.calls[0].targetPID == 4242)
        #expect(applier.calls[0].frame == SnapZonesModel.builtInZones[0].targetFrame(in: visible))
        #expect(statuses.last == "Snapped window")

        // Esc dismisses without invoking the applier.
        controller.show()
        let escEvent = try #require(
            NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: [],
                timestamp: 0,
                windowNumber: 0,
                context: nil,
                characters: "\u{1B}",
                charactersIgnoringModifiers: "\u{1B}",
                isARepeat: false,
                keyCode: UInt16(kVK_Escape)
            )
        )
        #expect(panel.handleShortcut(escEvent))
        #expect(!controller.isActive)
        #expect(applier.calls.count == 1)

        // Add custom zone (slot 8) and verify persistence + error reporting when Accessibility is missing.
        let added = try #require(
            controller.addCustomZone(
                id: "custom.pip", name: "Bottom-Left PiP", x: 0.0, y: 0.70, width: 0.30, height: 0.30)
        )
        #expect(storage.loadCustomZones() == [added])

        applier.nextOutcome = .missingAccessibility
        controller.show()
        let outcome = controller.selectDigit(8)
        #expect(outcome == .missingAccessibility)
        #expect(statuses.last == WindowAccessError.apiDisabled.statusMessage)

        controller.shutdown()
        #expect(controller.panel == nil)
        #expect(!controller.isActive)
    }

    @Test func appDelegateWiresSnapZonesCommandMenuAndShutdown() throws {
        let scratch = Scratch("snap-zones-delegate")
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

        let zones = try #require(delegate.snapZones)
        #expect(!zones.isActive)
        #expect(zones.allZones.count == 7)

        delegate.runFlashCommand("snap_zones")
        #expect(zones.isActive)

        zones.dismiss()
        #expect(!zones.isActive)

        delegate.menuActions.openSnapZones()
        #expect(zones.isActive)

        delegate.shutdown()
        #expect(delegate.snapZones == nil)
        #expect(!zones.isActive)
    }
}
