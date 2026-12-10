import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite struct CatalogsTests {
    @Test func kindLabelsCoverSettingsPaneAndAppleShortcut() {
        #expect(kindLabel(for: ResultRow.settingsPaneKind) == "Settings")
        #expect(kindLabel(for: ResultRow.appleShortcutKind) == "Shortcut")
    }

    @Test @MainActor func recordingPerformerInterceptsRecordedSchemesOnly() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-rec-perf-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let timingURL = dir.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingURL)
        let inner = FakePerformer()
        let recorder = RecordingPerformer(inner: inner, probe: probe)

        #expect(recorder.open(URL(string: "x-apple.systempreferences:com.apple.BluetoothSettings")!))
        #expect(recorder.open(URL(string: "shortcuts://open-shortcut?name=Demo")!))
        #expect(recorder.open(URL(string: "obsidian://open?vault=Notes")!))
        #expect(recorder.open(URL(string: "https://example.com/")!))
        #expect(recorder.open(URL(string: "http://example.com/")!))
        #expect(recorder.open(URL(string: "mailto:test@example.com")!))
        #expect(recorder.open(URL(string: "tel:+15551234567")!))
        #expect(recorder.open(URL(string: "facetime:ada@example.com")!))
        #expect(recorder.open(URL(string: "facetime-audio:+15551234567")!))
        #expect(recorder.open(URL(string: "myapp:open")!))

        #expect(inner.urls.map(\.absoluteString) == ["myapp:open"])
        probe.flush()
        let lines = try String(contentsOf: timingURL, encoding: .utf8)
            .split(separator: "\n")
            .map(String.init)
        #expect(lines.contains("open_url x-apple.systempreferences"))
        #expect(lines.contains("open_url shortcuts"))
        #expect(lines.contains("open_url obsidian"))
        #expect(lines.contains("open_url https"))
        #expect(lines.contains("open_url http"))
        #expect(lines.contains("open_url mailto"))
        #expect(lines.contains("open_url tel"))
        #expect(lines.contains("open_url facetime"))
        #expect(lines.contains("open_url facetime-audio"))
    }

    @Test @MainActor func actionExecutorMapsEveryProgramDoneOutcomeAndOrigin() {
        let f = ExecutorFixture()
        let executor = f.executor
        var nextID: UInt64 = 10
        executor.runProgram = { _ in
            defer { nextID += 1 }
            return nextID
        }
        var statuses: [(String?, ActionFailureKind, ActionOrigin)] = []
        executor.onStatus = { text, kind, origin in
            statuses.append((text, kind, origin))
        }

        let cases: [(ProgramOutcome, Int32, String?, ActionOrigin)] = [
            (.exited, 0, nil, .panel),
            (.exited, 1, "That shortcut failed", .panel),
            (.signalled, 9, "That shortcut failed", .hotkey),
            (.timedOut, 0, "That shortcut was stopped after 10 minutes", .panel),
            (.notStarted, 0, "Shortcuts could not be started", .panel),
            (.busy, 0, "Flash is already running 4 shortcuts", .hotkey),
            (.alreadyRunning, 0, "That shortcut is still running", .panel),
        ]

        for (outcome, code, expected, origin) in cases {
            statuses.removeAll()
            let expectedID = nextID
            executor.perform(.runProgram("apple_shortcuts:id"), row: nil, origin: origin)
            executor.handleProgramDone(
                ProgramDone(outcome: outcome, runID: expectedID, plugin: 12, exitCode: code))
            #expect(statuses.count == 1)
            #expect(statuses[0].0 == expected)
            #expect(statuses[0].1 == .program)
            #expect(statuses[0].2 == origin)
        }

        // Cancelled produces no status line.
        statuses.removeAll()
        let cancelID = nextID
        executor.perform(.runProgram("apple_shortcuts:id"), row: nil, origin: .panel)
        executor.handleProgramDone(
            ProgramDone(outcome: .cancelled, runID: cancelID, plugin: 12, exitCode: 0))
        #expect(statuses.isEmpty)

        // Unknown run id is ignored.
        executor.handleProgramDone(
            ProgramDone(outcome: .exited, runID: 999_999, plugin: 12, exitCode: 1))
        #expect(statuses.isEmpty)
    }

    @Test @MainActor func actionExecutorRecordsProgramUnderRecordMode() {
        let f = ExecutorFixture()
        var recorded: [String] = []
        f.executor.onRecordProgram = {
            recorded.append($0)
            return true
        }
        f.executor.perform(.runProgram("apple_shortcuts:abc"), row: nil, origin: .panel)
        #expect(recorded == ["apple_shortcuts"])
    }

    @Test @MainActor func appleShortcutsWatcherIgnoresNonShortcutsNotifications() {
        let center = NotificationCenter()
        var refreshes = 0
        let watcher = AppleShortcutsWatcher(notificationCenter: center, log: RecordingLogSink()) {
            refreshes += 1
        }
        defer { watcher.stop() }

        center.post(name: NSWorkspace.didDeactivateApplicationNotification, object: nil, userInfo: nil)
        center.post(name: NSWorkspace.didTerminateApplicationNotification, object: nil, userInfo: nil)
        #expect(refreshes == 0)
    }
}
