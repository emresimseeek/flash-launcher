import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Global Mic Mute")
@MainActor
struct MicMuteTests {
    @Test func toggleMutesUnmutesAndUpdatesIndicatorAndLabels() throws {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Built-in Mic")
        let indicator = RecordingMicMuteIndicator()
        var statuses: [String] = []

        let controller = MicMuteController(driver: driver, indicator: indicator)
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isMuted)
        #expect(!controller.didFlashMute)
        #expect(!indicator.isShown)
        #expect(controller.model.statusLabel == "MIC LIVE")

        // First toggle mutes and shows persistent floating LED pill.
        let r1 = controller.toggle()
        let s1 = try r1.get()
        #expect(s1.isMuted)
        #expect(controller.isMuted)
        #expect(controller.didFlashMute)
        #expect(indicator.isShown)
        #expect(indicator.showCount == 1)
        #expect(indicator.lastLabel == "MIC MUTED")
        #expect(controller.model.statusLabel == "MIC MUTED")
        #expect(controller.model.summaryText == "Mic Muted \u{00B7} Built-in Mic")
        #expect(controller.model.menuStateLabel == "Muted")
        #expect(statuses.last == "Mic Muted \u{00B7} Built-in Mic")

        // Second toggle unmutes and hides indicator immediately.
        let r2 = controller.toggle()
        let s2 = try r2.get()
        #expect(!s2.isMuted)
        #expect(!controller.isMuted)
        #expect(!controller.didFlashMute)
        #expect(!indicator.isShown)
        #expect(indicator.hideCount == 1)
        #expect(controller.model.statusLabel == "MIC LIVE")
        #expect(controller.model.summaryText == "Mic Live \u{00B7} Built-in Mic")
        #expect(controller.model.menuStateLabel == "Live")

        // Repeated toggle works consistently.
        _ = controller.toggle()
        #expect(controller.isMuted)
        #expect(indicator.isShown)
        #expect(driver.setCalls == [true, false, true])
    }

    @Test func missingDeviceUnsupportedMuteAndOsFailureStaySafeWithoutShowingIndicator() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "USB Mic")
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        // No default input device.
        driver.forcedReadError = .noInputDevice
        let noDeviceResult = controller.toggle()
        #expect(noDeviceResult == .failure(.noInputDevice))
        #expect(!controller.model.hasDevice)
        #expect(!controller.isMuted)
        #expect(!indicator.isShown)
        #expect(controller.model.summaryText == "No microphone detected")
        #expect(controller.model.menuStateLabel == "Unavailable")

        // Device exists on read, but mute property is not settable.
        driver.forcedReadError = nil
        driver.forcedSetError = .muteUnsupported
        let unsupportedResult = controller.toggle()
        #expect(unsupportedResult == .failure(.muteUnsupported))
        #expect(!controller.isMuted)
        #expect(!controller.didFlashMute)
        #expect(!indicator.isShown)
        #expect(controller.model.summaryText == "Default microphone does not support mute")

        // OS failure returns typed OSStatus without crashing.
        driver.forcedSetError = .osFailure(-50)
        let osErr = controller.setMuted(true)
        #expect(osErr == .failure(.osFailure(-50)))
        #expect(!indicator.isShown)
        #expect(controller.model.lastError?.logStatusCode == -50)
        #expect(controller.model.lastError?.logKind == "os_error")
    }

    @Test func shutdownRestoresOnlyWhenFlashInitiatedMute() {
        // Case 1: Flash muted the mic -> shutdown cleanly unmutes and hides indicator.
        let driver1 = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic")
        let indicator1 = RecordingMicMuteIndicator()
        let controller1 = MicMuteController(driver: driver1, indicator: indicator1)

        _ = controller1.toggle()
        #expect(controller1.isMuted)
        #expect(controller1.didFlashMute)
        #expect(indicator1.isShown)

        controller1.shutdown()
        #expect(!driver1.isMuted)
        #expect(driver1.setCalls == [true, false])
        #expect(!indicator1.isShown)
        #expect(!controller1.isMuted)
        #expect(!controller1.didFlashMute)

        // Case 2: Mic was already muted externally before Flash touched it -> shutdown hides pill only.
        let driver2 = RecordingMicMuteDriver(isMuted: true, deviceName: "Desk Mic")
        let indicator2 = RecordingMicMuteIndicator()
        let controller2 = MicMuteController(driver: driver2, indicator: indicator2)

        _ = controller2.refresh()
        #expect(controller2.isMuted)
        #expect(!controller2.didFlashMute)
        #expect(indicator2.isShown)

        controller2.shutdown()
        #expect(driver2.isMuted)
        #expect(driver2.setCalls.isEmpty)
        #expect(!indicator2.isShown)
    }

    @Test func defaultInputSwitchWhileMutedRefreshesIndicatorAndKeepsOldDeviceOwned() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: false)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)
        var mutedStates: [Bool] = []
        controller.onStateChange = { mutedStates.append($0.isMuted) }

        _ = controller.toggle()
        #expect(indicator.isShown)
        #expect(driver.observedDeviceIDs == [1])

        // A live microphone becomes the default: the LED must drop without a key press.
        driver.switchDefault(to: 2)
        #expect(!controller.isMuted)
        #expect(!indicator.isShown)
        #expect(controller.model.deviceID == 2)
        #expect(controller.model.flashMutedDeviceIDs == [1])
        #expect(driver.observedDeviceIDs == [1, 2])
        #expect(mutedStates == [true, false])

        // Switching back to the device Flash muted shows the LED again.
        driver.switchDefault(to: 1)
        #expect(controller.isMuted)
        #expect(indicator.isShown)
        #expect(driver.setCalls == [true])
    }

    @Test func outsideUnmuteClearsIndicatorReleasesOwnershipAndStopsListening() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        #expect(controller.didFlashMute)
        #expect(driver.isObserving)

        driver.setMutedOutside(false, deviceID: 1)
        #expect(!controller.isMuted)
        #expect(!controller.didFlashMute)
        #expect(!indicator.isShown)
        #expect(!driver.isObserving)

        // The user mutes it again outside Flash: that mute is the user's and survives quit.
        driver.setMutedOutside(true, deviceID: 1)
        controller.shutdown()
        #expect(driver.isMuted)
        #expect(driver.setCalls == [true])
    }

    @Test func unmuteRestoresOnlyDevicesFlashMuted() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: false)
        driver.addDevice(3, isMuted: true)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        driver.switchDefault(to: 2)
        _ = controller.toggle()
        #expect(controller.model.flashMutedDeviceIDs == [1, 2])

        _ = controller.toggle()
        #expect(!controller.isMuted)
        #expect(!controller.didFlashMute)
        #expect(!indicator.isShown)
        #expect(driver.mutedByDevice == [1: false, 2: false, 3: true])
        #expect(driver.setDeviceIDs == [1, 2, 2, 1])
        #expect(!driver.isObserving)
    }

    @Test func quitRestoresFlashMuteButLeavesMicrophonesTheUserMuted() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: false)
        driver.addDevice(3, isMuted: false)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        driver.switchDefault(to: 2)
        // The user deliberately mutes the new default: the LED follows, but Flash does not claim it.
        driver.setMutedOutside(true, deviceID: 2)
        #expect(controller.isMuted)
        #expect(indicator.isShown)
        #expect(controller.model.flashMutedDeviceIDs == [1])

        // Muting an already muted mic through Flash does not claim it either.
        _ = controller.setMuted(true)
        #expect(controller.model.flashMutedDeviceIDs == [1])
        let setsBeforeQuit = driver.setDeviceIDs

        controller.shutdown()
        #expect(driver.mutedByDevice == [1: false, 2: true, 3: false])
        #expect(driver.setDeviceIDs == setsBeforeQuit + [1])
        #expect(!driver.isObserving)
        #expect(!indicator.isShown)
        #expect(!controller.didFlashMute)
    }

    @Test func unreadableNewDefaultInputDropsMutedIndicator() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: false)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        #expect(indicator.isShown)

        driver.forcedReadError = .muteUnsupported
        driver.switchDefault(to: 2)
        #expect(!controller.isMuted)
        #expect(!indicator.isShown)
        #expect(controller.model.deviceID == nil)
        #expect(controller.model.lastError == .muteUnsupported)
    }

    @Test func outsideRemuteOfOwnedNonDefaultDeviceSurvivesQuit() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: false)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        driver.switchDefault(to: 2)
        #expect(controller.model.flashMutedDeviceIDs == [1])

        // Device 1 is no longer the default but stays observed, so the user's unmute releases it.
        driver.setMutedOutside(false, deviceID: 1)
        #expect(!controller.didFlashMute)
        driver.setMutedOutside(true, deviceID: 1)

        controller.shutdown()
        #expect(driver.mutedByDevice == [1: true, 2: false])
        #expect(driver.setDeviceIDs == [1])
    }

    @Test func shutdownStopsListeningSoLaterDeviceChangesAreIgnored() {
        let driver = RecordingMicMuteDriver(isMuted: false, deviceName: "Desk Mic", deviceID: 1)
        driver.addDevice(2, isMuted: true)
        let indicator = RecordingMicMuteIndicator()
        let controller = MicMuteController(driver: driver, indicator: indicator)

        _ = controller.toggle()
        controller.shutdown()
        let readsAfterShutdown = driver.readCount
        driver.switchDefault(to: 2)
        #expect(driver.readCount == readsAfterShutdown)
        #expect(!indicator.isShown)
        #expect(driver.setCalls == [true, false])
    }

    @Test func overlayPanelConfiguresClickThroughFloatingNonActivatingAttributes() {
        let panel = MicMuteOverlayPanel(screenFrameProvider: {
            CGRect(x: 0, y: 0, width: 1440, height: 900)
        })
        #expect(panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))
        #expect(!panel.isShown)
        #expect(panel.frame.width == MicMuteMetrics.pillWidth)
        #expect(panel.frame.height == MicMuteMetrics.pillHeight)
    }

    @Test func appDelegateWiresMicMuteCommandMenuAndShutdown() throws {
        let scratch = Scratch("mic-mute-delegate")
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

        let mic = try #require(delegate.micMute)
        #expect(!mic.isMuted)
        #expect(!delegate.model.isMicMuted)

        delegate.runFlashCommand("mic_mute")
        #expect(mic.isMuted)
        #expect(delegate.model.isMicMuted)

        delegate.menuActions.toggleMicMute()
        #expect(!mic.isMuted)
        #expect(!delegate.model.isMicMuted)

        // Mute again, then verify shutdown unmutes and clears references.
        delegate.menuActions.toggleMicMute()
        #expect(mic.isMuted)
        delegate.shutdown()
        #expect(delegate.micMute == nil)
        #expect(!delegate.model.isMicMuted)
        #expect(!mic.isMuted)
    }

    @Test func menuSetMicMutedRespectsWantedStateAndRefreshesStaleModel() throws {
        let driver = RecordingMicMuteDriver(isMuted: true, deviceName: "External Mic", deviceID: 7)
        let indicator = RecordingMicMuteIndicator()
        let mic = MicMuteController(driver: driver, indicator: indicator)

        // Before refresh, model still reports false while hardware is already muted outside Flash.
        #expect(!mic.isMuted)
        #expect(driver.isMuted)

        // Explicitly requesting mute (wanted = true) keeps the mic muted instead of toggling it live!
        let result = mic.setMuted(true)
        #expect(try result.get().isMuted)
        #expect(driver.isMuted)
        #expect(mic.isMuted)

        // Refreshing syncs external unmute cleanly without writing to CoreAudio.
        driver.isMuted = false
        let setCallsBefore = driver.setCalls.count
        let refreshed = mic.refresh()
        #expect(try !refreshed.get().isMuted)
        #expect(!mic.isMuted)
        #expect(driver.setCalls.count == setCallsBefore)

        // AppDelegate menuActions exposes both `setMicMuted` and `refreshMicMute`.
        let scratch = Scratch("mic-mute-menu-sync")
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

        delegate.menuActions.setMicMuted(true)
        #expect(delegate.model.isMicMuted)
        delegate.menuActions.setMicMuted(true)
        #expect(delegate.model.isMicMuted)
        delegate.menuActions.setMicMuted(false)
        #expect(!delegate.model.isMicMuted)
        delegate.menuActions.refreshMicMute()
        #expect(!delegate.model.isMicMuted)
    }
}
