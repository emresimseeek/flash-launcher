import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite(.serialized) @MainActor struct SysTests {
    @Test func featureBitsMatchHeader() {
        #expect(Core.Features.processes.rawValue == UInt64(FLASH_CONFIG_FLAG_PROCESSES))
        #expect(Core.Features.audioDevices.rawValue == UInt64(FLASH_CONFIG_FLAG_AUDIO_DEVICES))
        #expect(Core.Features.timers.rawValue == UInt64(FLASH_CONFIG_FLAG_TIMERS))
    }

    @Test func processesAudioAndTimersRoundTrip() async throws {
        let dir = testDataDirectory("sys-wrapper")
        let collector = EventLog()
        let core = try Core(
            dataDirectory: dir,
            features: [.processes, .audioDevices, .timers],
            onEvent: { collector.record($0) }
        )

        try core.setProcesses([
            ProcessRecord(
                pid: 42,
                startUs: 1_000,
                footprintBytes: 312 * 1024 * 1024,
                name: "node",
                iconKey: "",
                ports: [3000]
            )
        ])
        let procQ = try core.search("3000", scope: .processes)
        let procBlock = try await collector.block(procQ)
        #expect(procBlock.count == 1)
        #expect(try procBlock.record(at: 0).title == "node")
        #expect(try core.activate(queryNo: procQ, blockNo: procBlock.blockNo, row: 0) == .quitProcess("42.1000"))

        try core.setAudioDevices([
            AudioDeviceRecord(
                uid: "uid-1",
                name: "Speakers",
                directions: .output,
                transport: .builtIn,
                flags: .defaultOutput
            )
        ])
        let audioQ = try core.search("", scope: .audioOutput)
        let audioBlock = try await collector.block(audioQ)
        #expect(audioBlock.count == 1)
        #expect(
            try core.activate(queryNo: audioQ, blockNo: audioBlock.blockNo, row: 0)
                == .setAudioDevice(direction: "output", uid: "uid-1")
        )

        try core.testSetClock(unixMs: 1_795_600_800_000)
        let timerQ = try core.search("timer 10m tea", scope: .root)
        let timerBlock = try await collector.block(timerQ)
        #expect(try core.activate(queryNo: timerQ, blockNo: timerBlock.blockNo, row: 0) == .timersChanged)
        let timers = try core.timerList()
        #expect(timers.count == 1)
        #expect(timers[0].shortText == "10m")
        try core.editTimer(id: timers[0].id, edit: .stop)
        #expect(try core.timerList().isEmpty)
    }
}
