import Foundation
import Testing

/// What the settings window leaves behind, by VM region and by heap class, for profiling
/// (`FLASH_UI_SETTINGS_PROBE=<folder>`, where the reports go); not part of `just check`.
enum SettingsProbe {
    static var folder: String? { ProcessInfo.processInfo.environment["FLASH_UI_SETTINGS_PROBE"] }
    static var isEnabled: Bool { AppUnderTest.isEnabled && folder != nil }

    /// Runs a developer tool on `pid` and saves its output as `<name>.txt`.
    static func save(_ tool: String, _ arguments: [String], as name: String) {
        guard let folder else { return }
        let out = URL(filePath: folder).appending(path: "\(name).txt")
        runTool(tool, arguments: arguments, writingTo: out)
    }

    static func snapshot(_ pid: pid_t, _ label: String) {
        save("/usr/bin/vmmap", ["-summary", "\(pid)"], as: "vmmap-\(label)")
        save("/usr/bin/heap", ["-s", "\(pid)"], as: "heap-\(label)")
    }
}

@Suite(.enabled(if: SettingsProbe.isEnabled), .serialized)
struct SettingsMemory {
    /// Settle pauses before taking vmmap/heap snapshots so autoreleased SwiftUI buffers drain.
    private static let beforeSnapshotSettleUs: useconds_t = 2_000_000
    private static let afterCloseSettleUs: useconds_t = 3_000_000

    @Test(.enabled(if: SettingsProbe.isEnabled), .timeLimit(.minutes(5)))
    func settingsWindowMemoryByRegion() throws {
        try AppUnderTest.preflight()
        let scratch = Scratch("settings-memory")
        let flash = try AppUnderTest.start(
            data: scratch.path("data"), config: baseConfig(), cache: scratch.path("cache"),
            timing: scratch.path("timing.log"), extra: suiteArguments)
        defer { AppUnderTest.terminate(flash.pid) }
        _ = try showPanel(flash)
        try hidePanel(flash)
        usleep(Self.beforeSnapshotSettleUs)
        var line = "settings-probe before=\(fmt(try footprintMB(flash.pid)))"
        SettingsProbe.snapshot(flash.pid, "0-before")
        for round in 1...3 {
            let window = try openSettings(flash)
            for page in ["general", "commands", "quicklinks", "advanced"] {
                try showSettingsPage(page, in: window)
            }
            // The window may become key through the activation fallback a moment later.
            _ = AXReader.wait(3, { AXReader.frontmostPID() == flash.pid })
            try closeSettings(flash)
            usleep(Self.afterCloseSettleUs)
            line += " after\(round)=\(fmt(try footprintMB(flash.pid)))"
            SettingsProbe.snapshot(flash.pid, "\(round)-after")
        }
        print(line)
    }
}
