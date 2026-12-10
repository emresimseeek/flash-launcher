import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class FakeTerminalBridge: TerminalSystemBridge {
    var runningBundleIDs: Set<String> = []
    var serviceResults: [String: Bool] = [:]
    var appURLs: [String: URL] = [:]
    var performedServices: [(name: String, folder: String)] = []
    var openedFiles: [(urls: [URL], app: URL)] = []
    var openedURLs: [URL] = []

    func isRunning(bundleID: String) -> Bool {
        runningBundleIDs.contains(bundleID)
    }

    func performService(_ name: String, folder: String) -> Bool {
        performedServices.append((name, folder))
        return serviceResults[name] ?? true
    }

    func applicationURL(bundleID: String) -> URL? {
        appURLs[bundleID]
    }

    func open(_ urls: [URL], withApplicationAt appURL: URL, done: @escaping @MainActor (Bool) -> Void) {
        openedFiles.append((urls, appURL))
        done(true)
    }

    func openURL(_ url: URL, done: @escaping @MainActor (Bool) -> Void) {
        openedURLs.append(url)
        done(true)
    }
}

@Suite("Shell & Terminals")
struct ShellTerminalsTests {
    @Test @MainActor
    func terminalOpenerUsesServiceWhenRunningAndFolderWhenCold() {
        let dir = Scratch("terminal-opener")
        let bridge = FakeTerminalBridge()
        bridge.appURLs["com.apple.Terminal"] = URL(filePath: "/System/Applications/Utilities/Terminal.app")
        let opener = LiveTerminalOpener(bridge: bridge, dataDirectory: dir.url, log: RecordingLogSink())

        // Cold: skips service and opens folder with Terminal.app.
        var failure: String? = "unset"
        opener.open(payload: "terminal\ntab\n/tmp\n\n") { failure = $0 }
        #expect(failure == nil)
        #expect(bridge.performedServices.isEmpty)
        #expect(bridge.openedFiles.count == 1)

        // Running: invokes AppKit service directly.
        bridge.runningBundleIDs.insert("com.apple.Terminal")
        opener.open(payload: "terminal\ntab\n/tmp\n\n") { failure = $0 }
        #expect(failure == nil)
        #expect(bridge.performedServices.count == 1)
        #expect(bridge.performedServices[0].name == "New Terminal Tab at Folder")
        #expect(bridge.performedServices[0].folder == "/tmp")
    }

    @Test @MainActor
    func terminalOpenerWritesScriptForCommandAndCleansUp() {
        let dir = Scratch("terminal-script")
        let bridge = FakeTerminalBridge()
        bridge.appURLs["com.apple.Terminal"] = URL(filePath: "/System/Applications/Utilities/Terminal.app")
        let opener = LiveTerminalOpener(bridge: bridge, dataDirectory: dir.url, log: RecordingLogSink())

        var failure: String? = "unset"
        opener.open(payload: "terminal\nwindow\n/tmp\n\n#!/bin/sh\necho hi\n") { failure = $0 }
        #expect(failure == nil)
        #expect(bridge.openedFiles.count == 1)
        let scriptURL = bridge.openedFiles[0].urls[0]
        #expect(scriptURL.pathExtension == "command")
        #expect(FileManager.default.fileExists(atPath: scriptURL.path(percentEncoded: false)))

        opener.cleanupScripts()
        #expect(!FileManager.default.fileExists(atPath: scriptURL.path(percentEncoded: false)))
    }

    @Test @MainActor
    func recordingTerminalOpenerWritesProbeLines() {
        let dir = Scratch("terminal-record")
        let timing = dir.url.appending(path: "timing.log")
        let probe = TimingProbe(file: timing)
        let opener = RecordingTerminalOpener(probe: probe)

        var failure: String? = "unset"
        opener.open(payload: "ghostty\ntab\n/tmp\n\n") { failure = $0 }
        #expect(failure == nil)
        probe.flush()
        let lines = (try? String(contentsOf: timing, encoding: .utf8)) ?? ""
        #expect(lines.contains("terminal_open kind=tab route=service command=0"))
    }

    @Test @MainActor
    func integrationsSettingsModelReadsAndWritesCoreSettings() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["shell.history"] = "true"
            $0.settings["terminals.preferred"] = "\"terminal\""
            $0.settings["packages.enabled"] = "false"
        }
        let model = IntegrationsSettingsModel(core: core)
        #expect(model.shellHistory == true)
        #expect(model.preferredTerminal == "terminal")
        #expect(model.homebrewEnabled == false)

        model.setShellHistory(false)
        model.setPreferredTerminal("ghostty")
        model.setHomebrewEnabled(true)
        model.clearShellHistory()

        #expect(model.shellHistory == false)
        #expect(model.preferredTerminal == "ghostty")
        #expect(model.homebrewEnabled == true)
        #expect(core.state.withLock { $0.shellHistoryClearCount } == 1)
    }

    @Test @MainActor
    func outputScopeFollowsTailWhenAtEndAndStaysWhenScrolledUp() {
        let core = FakeCore()
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        session.enter(.output(command: "echo hi"))

        let block1 = FakeBlock(
            queryNo: session.latestQueryNo, blockNo: 1,
            rows: [
                ResultRow(title: "Running…", iconKey: "shell.status", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 1", iconKey: "", kind: ResultRow.outputLineKind),
            ])
        session.deliver(block1)
        #expect(session.selection == 1)

        // New line arrives while on tail -> selection follows to new last line.
        let block2 = FakeBlock(
            queryNo: session.latestQueryNo, blockNo: 2,
            rows: [
                ResultRow(title: "Running…", iconKey: "shell.status", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 1", iconKey: "", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 2", iconKey: "", kind: ResultRow.outputLineKind),
            ])
        session.deliver(block2)
        #expect(session.selection == 2)

        // User scrolls up to line 1 -> subsequent line does not jump selection away.
        session.select(row: 1)
        let block3 = FakeBlock(
            queryNo: session.latestQueryNo, blockNo: 3,
            rows: [
                ResultRow(title: "Done", iconKey: "shell.status", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 1", iconKey: "", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 2", iconKey: "", kind: ResultRow.outputLineKind),
                ResultRow(title: "line 3", iconKey: "", kind: ResultRow.outputLineKind),
            ])
        session.deliver(block3)
        #expect(session.selection == 1)
    }
}
