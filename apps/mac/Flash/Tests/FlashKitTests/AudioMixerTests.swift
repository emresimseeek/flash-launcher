import AppKit
import CoreAudio
import Foundation
import Testing

@testable import FlashKit

@Suite("Audio Device Mixer & Routing HUD")
@MainActor
struct AudioMixerTests {
    private static func makeSampleOutputs() -> [AudioMixerDevice] {
        [
            AudioMixerDevice(
                deviceID: 11,
                uid: "HDMI-LG-UltraFine-4K-UID",
                name: "LG UltraFine HDMI",
                isOutput: true,
                transport: .hdmi,
                isDefault: false,
                volumePercent: 100,
                isVolumeSettable: false,
                isMuted: false,
                isMuteSettable: false
            ),
            AudioMixerDevice(
                deviceID: 12,
                uid: "BuiltInSpeakerDevice-UID",
                name: "MacBook Pro Speakers",
                isOutput: true,
                transport: .builtIn,
                isDefault: true,
                volumePercent: 60,
                isVolumeSettable: true,
                isMuted: false,
                isMuteSettable: true
            ),
            AudioMixerDevice(
                deviceID: 13,
                uid: "BT-AirPodsPro-Alex-UID",
                name: "Alex AirPods Pro",
                isOutput: true,
                transport: .bluetooth,
                isDefault: false,
                volumePercent: 80,
                isVolumeSettable: true,
                isMuted: false,
                isMuteSettable: true
            ),
        ]
    }

    private static func makeSampleInputs() -> [AudioMixerDevice] {
        [
            AudioMixerDevice(
                deviceID: 21,
                uid: "USB-ShureMV7-UID",
                name: "Shure MV7 USB",
                isOutput: false,
                transport: .usb,
                isDefault: false,
                volumePercent: 70,
                isVolumeSettable: true,
                isMuted: false,
                isMuteSettable: true
            ),
            AudioMixerDevice(
                deviceID: 22,
                uid: "BuiltInMic-UID",
                name: "MacBook Pro Microphone",
                isOutput: false,
                transport: .builtIn,
                isDefault: true,
                volumePercent: 85,
                isVolumeSettable: true,
                isMuted: false,
                isMuteSettable: true
            ),
        ]
    }

    @Test func tabsDefaultFirstSortingAndTransportMapping() {
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeBuiltIn) == .builtIn)
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeBluetooth) == .bluetooth)
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeUSB) == .usb)
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeHDMI) == .hdmi)
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeAirPlay) == .airPlay)
        #expect(AudioTransportKind.from(coreAudioTransport: kAudioDeviceTransportTypeVirtual) == .virtual)

        let model = AudioMixerModel()
        model.applyDevices(
            AudioMixerDeviceList(outputs: Self.makeSampleOutputs(), inputs: Self.makeSampleInputs())
        )

        // Default output is pinned first despite arriving in the middle.
        #expect(model.activeTab == .outputs)
        #expect(model.outputs.map(\.deviceID) == [12, 13, 11])
        #expect(model.selectedDevice?.deviceID == 12)

        // Switching to Inputs pins the default input first and resets selection to index 0.
        #expect(model.toggleTab() == .inputs)
        #expect(model.inputs.map(\.deviceID) == [22, 21])
        #expect(model.selectedDevice?.deviceID == 22)

        // Wraparound Up/Down selection.
        #expect(model.selectNext() == 1)
        #expect(model.selectNext() == 0)
        #expect(model.selectPrevious() == 1)
    }

    @Test func volumeSteppingClampingPresetsMuteAndDefaultSwitchDriverCalls() {
        let driver = RecordingAudioMixerDriver(
            stubOutputs: Self.makeSampleOutputs(),
            stubInputs: Self.makeSampleInputs()
        )
        let controller = AudioMixerController(driver: driver)
        controller.show()

        // Default output is device 12 at 60%. Step +5% -> 65%, fine +1% -> 66%.
        #expect(controller.stepSelectedVolume(delta: AudioMixerMetrics.volumeStepPercent))
        #expect(driver.setVolumeCalls.last == .init(deviceID: 12, isOutput: true, percent: 65))
        #expect(controller.stepSelectedVolume(delta: AudioMixerMetrics.volumeFineStepPercent))
        #expect(driver.setVolumeCalls.last == .init(deviceID: 12, isOutput: true, percent: 66))

        // Clamping beyond 100 and below 0.
        #expect(controller.setVolume(deviceID: 12, percent: 145))
        #expect(driver.setVolumeCalls.last == .init(deviceID: 12, isOutput: true, percent: 100))
        #expect(controller.setVolume(deviceID: 12, percent: -20))
        #expect(driver.setVolumeCalls.last == .init(deviceID: 12, isOutput: true, percent: 0))

        // Quick presets: 75%, then Mute toggles hardware mute.
        #expect(controller.applyPresetToSelected(.threeQuarters))
        #expect(driver.setVolumeCalls.last == .init(deviceID: 12, isOutput: true, percent: 75))
        #expect(controller.applyPresetToSelected(.mute))
        #expect(driver.setMuteCalls.last == .init(deviceID: 12, isOutput: true, muted: true))
        #expect(controller.toggleMuteSelected())
        #expect(driver.setMuteCalls.last == .init(deviceID: 12, isOutput: true, muted: false))

        // Switch default output to Bluetooth AirPods (device 13).
        #expect(controller.setDefaultDevice(deviceID: 13))
        #expect(driver.setDefaultCalls.last == .init(deviceID: 13, isOutput: true))
        #expect(controller.model.outputs.first?.deviceID == 13)
        #expect(controller.model.outputs.first?.isDefault == true)

        // Switch to Inputs tab and set USB Shure MV7 (device 21) as default input.
        controller.switchTab(.inputs)
        #expect(controller.setDefaultDevice(deviceID: 21))
        #expect(driver.setDefaultCalls.last == .init(deviceID: 21, isOutput: false))
        #expect(controller.model.inputs.first?.deviceID == 21)
    }

    @Test func readOnlyVolumeHardwareProtectionRefusesMutations() {
        let driver = RecordingAudioMixerDriver(
            stubOutputs: Self.makeSampleOutputs(),
            stubInputs: Self.makeSampleInputs()
        )
        let controller = AudioMixerController(driver: driver)
        controller.show()

        // Device 11 (LG UltraFine HDMI) has isVolumeSettable = false and isMuteSettable = false.
        let hdmiIdx = controller.model.outputs.firstIndex(where: { $0.deviceID == 11 })!
        controller.selectIndex(hdmiIdx)

        #expect(!controller.setVolume(deviceID: 11, percent: 50))
        #expect(!controller.stepSelectedVolume(delta: 5))
        #expect(!controller.applyPresetToSelected(.half))
        #expect(!controller.toggleMuteSelected())
        #expect(driver.setVolumeCalls.isEmpty)
        #expect(driver.setMuteCalls.isEmpty)
    }

    @Test func zeroSensitiveDeviceNameOrUIDLoggingNegativeTest() {
        let driver = RecordingAudioMixerDriver(
            stubOutputs: Self.makeSampleOutputs(),
            stubInputs: Self.makeSampleInputs()
        )
        let log = RecordingLogSink()
        let controller = AudioMixerController(driver: driver, log: log)

        controller.show()
        _ = controller.setVolume(deviceID: 12, percent: 50)
        _ = controller.toggleMute(deviceID: 12)
        _ = controller.setDefaultDevice(deviceID: 13)
        controller.switchTab(.inputs)
        _ = controller.setDefaultDevice(deviceID: 21)
        controller.hide()

        // Numeric-only telemetry is logged.
        #expect(
            log.lines.contains {
                $0.contains("audio_mixer")
                    && $0.contains("shown=1")
                    && $0.contains("outputs=3")
                    && $0.contains("inputs=2")
                    && $0.contains("action=open")
            }
        )
        #expect(log.lines.contains { $0.contains("action=set_default") })
        #expect(log.lines.contains { $0.contains("action=hide") })

        // Negative privacy test: NEVER log device names, Bluetooth/AirPlay names, or UIDs.
        let forbiddenTokens = [
            "MacBook Pro Speakers",
            "Alex AirPods Pro",
            "AirPods",
            "LG UltraFine",
            "Shure MV7",
            "MacBook Pro Microphone",
            "BT-AirPodsPro-Alex-UID",
            "HDMI-LG-UltraFine-4K-UID",
            "USB-ShureMV7-UID",
            "BuiltInSpeakerDevice-UID",
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
        }
    }

    @Test func liveOverlayZeroPanelAndZeroListenersWhenHiddenEscAndShutdown() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveAudioMixerDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemCoreAudio: false
        )
        let controller = AudioMixerController(driver: liveDriver)
        defer { controller.shutdown() }

        // Hidden before show: zero NSPanel and zero CoreAudio listeners.
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isListening)

        // Show installs listeners and creates panel.
        controller.show()
        liveDriver.showOrUpdate(
            snapshot: AudioMixerSnapshot(
                isShown: true,
                activeTab: .outputs,
                outputs: Self.makeSampleOutputs(),
                inputs: Self.makeSampleInputs(),
                selectedIndex: 0,
                statusMessage: nil,
                summaryText: "Audio Mixer \u{00B7} 3 out / 2 in"
            )
        )
        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(liveDriver.isListening)
        #expect(panel.renderedRowCount == 3)
        #expect(panel.isFloatingPanel)
        #expect(panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Esc (`cancelOperation`) closes HUD, removes listeners, and destroys panel.
        panel.cancelOperation(nil)
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isListening)

        // Re-open then shutdown tears down panel and listeners unconditionally.
        controller.show()
        #expect(liveDriver.isListening)
        controller.shutdown()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isListening)
    }

    @Test func appDelegateWiresAudioMixerCommandsMenuAndShutdown() throws {
        let scratch = Scratch("audio-mixer-delegate")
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

        let mixer = try #require(delegate.audioMixer)
        #expect(!mixer.isShown)
        #expect(!mixer.isListening)
        #expect(!delegate.model.isAudioMixerVisible)
        #expect(delegate.model.audioMixerSummary == "Audio Mixer")

        // Flash command toggles HUD open and closed.
        delegate.runFlashCommand("audio_mixer")
        #expect(mixer.isShown)
        #expect(mixer.isListening)
        #expect(delegate.model.isAudioMixerVisible)

        delegate.runFlashCommand("audio_mixer")
        #expect(!mixer.isShown)
        #expect(!mixer.isListening)
        #expect(!delegate.model.isAudioMixerVisible)

        // Direct tab commands open Outputs or Inputs tab cleanly.
        delegate.runFlashCommand("audio_mixer_inputs")
        #expect(mixer.isShown)
        #expect(mixer.model.activeTab == .inputs)

        delegate.menuActions.openAudioMixerTab(.outputs)
        #expect(mixer.model.activeTab == .outputs)

        delegate.menuActions.toggleAudioMixer()
        #expect(!mixer.isShown)

        delegate.menuActions.toggleAudioMixer()
        #expect(mixer.isShown)
        delegate.shutdown()
        #expect(delegate.audioMixer == nil)
        #expect(!mixer.isListening)
        #expect(!delegate.model.isAudioMixerVisible)
    }

    @Test func sliderTicksReuseExistingRowViewsWithoutDestroyingSlider() {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let panel = AudioMixerOverlayPanel(screenFrameProvider: { visible }, ordersOnScreen: false)
        var outputs = Self.makeSampleOutputs()
        let inputs = Self.makeSampleInputs()

        panel.showOrUpdate(
            snapshot: AudioMixerSnapshot(
                isShown: true,
                activeTab: .outputs,
                outputs: outputs,
                inputs: inputs,
                selectedIndex: 0,
                statusMessage: nil,
                summaryText: "Audio Mixer"
            )
        )
        let initialIDs = panel.rowIdentities
        #expect(initialIDs.count == outputs.count)

        // Continuous volume slider ticks update rows in place so the dragged NSSlider is never destroyed.
        outputs[0] = AudioMixerDevice(
            deviceID: outputs[0].deviceID,
            uid: outputs[0].uid,
            name: outputs[0].name,
            isOutput: outputs[0].isOutput,
            transport: outputs[0].transport,
            isDefault: outputs[0].isDefault,
            volumePercent: 42,
            isVolumeSettable: outputs[0].isVolumeSettable,
            isMuted: outputs[0].isMuted,
            isMuteSettable: outputs[0].isMuteSettable
        )
        panel.showOrUpdate(
            snapshot: AudioMixerSnapshot(
                isShown: true,
                activeTab: .outputs,
                outputs: outputs,
                inputs: inputs,
                selectedIndex: 0,
                statusMessage: nil,
                summaryText: "Audio Mixer"
            )
        )
        #expect(panel.rowIdentities == initialIDs)
    }
}
