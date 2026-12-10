import CoreAudio
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class FakeAudioHAL: AudioDeviceHAL, @unchecked Sendable {
    struct Dev {
        let id: AudioObjectID
        let uid: String
        let name: String
        let outStreams: Bool
        let inStreams: Bool
        let canDefaultOut: Bool
        let canDefaultIn: Bool
        let transport: UInt32
    }

    var devices: [Dev] = []
    var defaultOut: AudioObjectID?
    var defaultIn: AudioObjectID?
    var setCalls: [(device: AudioObjectID, output: Bool)] = []
    var listCalls = 0
    var setStatus: OSStatus = noErr

    func allDeviceIDs() -> [AudioObjectID] {
        listCalls += 1
        return devices.map(\.id)
    }

    func defaultDevice(output: Bool) -> AudioObjectID? { output ? defaultOut : defaultIn }
    func hasStreams(device: AudioObjectID, output: Bool) -> Bool {
        guard let d = devices.first(where: { $0.id == device }) else { return false }
        return output ? d.outStreams : d.inStreams
    }

    func canBeDefault(device: AudioObjectID, output: Bool) -> Bool {
        guard let d = devices.first(where: { $0.id == device }) else { return false }
        return output ? d.canDefaultOut : d.canDefaultIn
    }

    func deviceName(_ device: AudioObjectID) -> String? { devices.first(where: { $0.id == device })?.name }
    func deviceUID(_ device: AudioObjectID) -> String? { devices.first(where: { $0.id == device })?.uid }
    func transportType(_ device: AudioObjectID) -> UInt32 { devices.first(where: { $0.id == device })?.transport ?? 0 }
    func translateUID(_ uid: String) -> AudioObjectID? { devices.first(where: { $0.uid == uid })?.id }

    func setDefaultDevice(_ device: AudioObjectID, output: Bool) -> OSStatus {
        setCalls.append((device, output))
        return setStatus
    }
}

private final class SilentAudioLog: LogSink, @unchecked Sendable {
    func write(_ level: LogLevel, _ message: String) {}
}

@Suite(.serialized) @MainActor struct AudioDevicesTests {
    @Test func listReadsDirectionsDefaultsAndDropsNonDefaultable() {
        let hal = FakeAudioHAL()
        hal.devices = [
            .init(
                id: 1, uid: "spk", name: "Built-in Speakers", outStreams: true, inStreams: false,
                canDefaultOut: true, canDefaultIn: false, transport: kAudioDeviceTransportTypeBuiltIn
            ),
            .init(
                id: 2, uid: "mic", name: "USB Mic", outStreams: false, inStreams: true,
                canDefaultOut: false, canDefaultIn: true, transport: kAudioDeviceTransportTypeUSB
            ),
            .init(
                id: 3, uid: "nodefault", name: "Hidden", outStreams: true, inStreams: true,
                canDefaultOut: false, canDefaultIn: false, transport: kAudioDeviceTransportTypeVirtual
            ),
        ]
        hal.defaultOut = 1
        hal.defaultIn = 2

        let controller = AudioDevices(hal: hal, log: SilentAudioLog())
        let list = controller.listDevices()
        #expect(list.count == 2)
        #expect(list[0].uid == "spk")
        #expect(list[0].directions == .output)
        #expect(list[0].flags == .defaultOutput)
        #expect(list[0].transport == .builtIn)
        #expect(list[1].uid == "mic")
        #expect(list[1].directions == .input)
        #expect(list[1].flags == .defaultInput)
        #expect(list[1].transport == .usb)
    }

    @Test func setTranslatesUIDAndReportsMissing() {
        let hal = FakeAudioHAL()
        hal.devices = [
            .init(
                id: 7, uid: "airpods", name: "AirPods", outStreams: true, inStreams: true,
                canDefaultOut: true, canDefaultIn: true, transport: kAudioDeviceTransportTypeBluetooth
            )
        ]
        let controller = AudioDevices(hal: hal, log: SilentAudioLog())
        #expect(controller.setDefault(direction: "output", uid: "airpods", name: "AirPods") == nil)
        #expect(hal.setCalls.count == 1)
        #expect(hal.setCalls[0].device == 7)
        #expect(hal.setCalls[0].output == true)

        let missing = controller.setDefault(direction: "output", uid: "gone", name: "Old")
        #expect(missing == "Old is no longer connected")
    }

    @Test func recordingTwinSetsNothing() {
        let hal = FakeAudioHAL()
        hal.devices = [
            .init(
                id: 7, uid: "spk", name: "Speakers", outStreams: true, inStreams: false,
                canDefaultOut: true, canDefaultIn: false, transport: kAudioDeviceTransportTypeBuiltIn
            )
        ]
        hal.defaultOut = 7
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-audio-rec-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appending(path: "timing.log")
        let probe = TimingProbe(file: file)
        let twin = RecordingAudioDevices(hal: hal, probe: probe)
        #expect(twin.setDefault(direction: "output", uid: "spk", name: "Speakers") == nil)
        #expect(hal.setCalls.isEmpty)
        probe.flush()
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        #expect(text.contains("audio_set output current=1"))
    }
}
