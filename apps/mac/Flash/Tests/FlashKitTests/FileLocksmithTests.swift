import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("File Locksmith Native HUD")
@MainActor
struct FileLocksmithTests {
    private static func makeSampleHolders(ownPID: Int32 = 9999) -> [FileLockHolder] {
        [
            FileLockHolder(
                pid: 4201,
                processName: "Preview",
                executablePath: "/System/Applications/Preview.app/Contents/MacOS/Preview",
                bundleID: "com.apple.Preview",
                isGUIApp: true,
                lockKind: .openFile,
                matchedPathCount: 2,
                isProtected: false
            ),
            FileLockHolder(
                pid: 4202,
                processName: "zsh",
                executablePath: "/bin/zsh",
                bundleID: nil,
                isGUIApp: false,
                lockKind: .workingDirectory,
                matchedPathCount: 1,
                isProtected: false
            ),
            FileLockHolder(
                pid: 1,
                processName: "launchd",
                executablePath: "/sbin/launchd",
                bundleID: nil,
                isGUIApp: false,
                lockKind: .openFile,
                matchedPathCount: 1,
                isProtected: FileLocksmithModel.isProtectedProcess(
                    pid: 1, processName: "launchd", bundleID: nil, ownPID: ownPID)
            ),
            FileLockHolder(
                pid: ownPID,
                processName: "Flash",
                executablePath: "/Applications/Flash.app/Contents/MacOS/Flash",
                bundleID: "app.flashlauncher.flash",
                isGUIApp: true,
                lockKind: .workingDirectory,
                matchedPathCount: 1,
                isProtected: FileLocksmithModel.isProtectedProcess(
                    pid: ownPID, processName: "Flash", bundleID: "app.flashlauncher.flash", ownPID: ownPID)
            ),
            FileLockHolder(
                pid: 312,
                processName: "WindowServer",
                executablePath: "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer",
                bundleID: "com.apple.windowserver",
                isGUIApp: false,
                lockKind: .openFile,
                matchedPathCount: 1,
                isProtected: FileLocksmithModel.isProtectedProcess(
                    pid: 312, processName: "WindowServer", bundleID: "com.apple.windowserver", ownPID: ownPID)
            ),
        ]
    }

    @Test func fileAndDirectoryPrefixMatchingAndPathNormalization() {
        // Exact file match only for regular files.
        #expect(
            FileLocksmithModel.matchesTarget(
                candidatePath: "/Users/alice/Projects/report.pdf",
                targetPath: "/Users/alice/Projects/report.pdf",
                isDirectory: false
            )
        )
        #expect(
            !FileLocksmithModel.matchesTarget(
                candidatePath: "/Users/alice/Projects/report.pdf.bak",
                targetPath: "/Users/alice/Projects/report.pdf",
                isDirectory: false
            )
        )

        // Directory matches self and descendants, never sibling directories with shared prefix.
        #expect(
            FileLocksmithModel.matchesTarget(
                candidatePath: "/Users/alice/Projects",
                targetPath: "/Users/alice/Projects/",
                isDirectory: true
            )
        )
        #expect(
            FileLocksmithModel.matchesTarget(
                candidatePath: "/Users/alice/Projects/sub/secret.db",
                targetPath: "/Users/alice/Projects",
                isDirectory: true
            )
        )
        #expect(
            !FileLocksmithModel.matchesTarget(
                candidatePath: "/Users/alice/Projects2/file.txt",
                targetPath: "/Users/alice/Projects",
                isDirectory: true
            )
        )

        // Normalization trims quotes and file:// URLs without reading disk contents.
        #expect(
            FileLocksmithModel.normalizeRawPath("  \"/tmp/demo/file.txt\"  ") == "/tmp/demo/file.txt"
        )
        #expect(
            FileLocksmithModel.normalizeRawPath("file:///tmp/demo/folder/") == "/tmp/demo/folder"
        )
        #expect(FileLocksmithModel.normalizeRawPath("   ") == nil)
    }

    @Test func protectedProcessShieldBlocksSystemAndOwnProcess() {
        let ownPID: Int32 = 9999
        #expect(
            FileLocksmithModel.isProtectedProcess(pid: 0, processName: "kernel_task", bundleID: nil, ownPID: ownPID)
        )
        #expect(FileLocksmithModel.isProtectedProcess(pid: 1, processName: "launchd", bundleID: nil, ownPID: ownPID))
        #expect(FileLocksmithModel.isProtectedProcess(pid: ownPID, processName: "Flash", bundleID: nil, ownPID: ownPID))
        #expect(
            FileLocksmithModel.isProtectedProcess(
                pid: 222, processName: "WindowServer", bundleID: nil, ownPID: ownPID
            )
        )
        #expect(
            FileLocksmithModel.isProtectedProcess(
                pid: 333, processName: "loginwindow", bundleID: "com.apple.loginwindow", ownPID: ownPID
            )
        )
        #expect(
            !FileLocksmithModel.isProtectedProcess(
                pid: 4201, processName: "Preview", bundleID: "com.apple.Preview", ownPID: ownPID
            )
        )

        let targetPath = "/Users/alice/Work/Design.sketch"
        let driver = RecordingFileLocksmithDriver(stubHolders: Self.makeSampleHolders(ownPID: ownPID))
        driver.stubTargets[targetPath] = FileLocksmithResolvedTarget(
            path: targetPath,
            canonicalPath: targetPath,
            displayName: "Design.sketch",
            isDirectory: false
        )
        let controller = FileLocksmithController(driver: driver)
        controller.inspectPath(targetPath)

        // Attempting graceful Quit or Force Quit on pid 1, ownPID, or WindowServer is blocked with 0 signals.
        for protectedPID: Int32 in [1, ownPID, 312] {
            #expect(controller.requestGracefulQuit(pid: protectedPID) == .protectedProcess)
            #expect(controller.requestForceQuit(pid: protectedPID) == .protectedProcess)
            #expect(controller.requestForceQuit(pid: protectedPID) == .protectedProcess)
        }
        #expect(driver.gracefulQuitPIDs.isEmpty)
        #expect(driver.forceQuitPIDs.isEmpty)
    }

    @Test func gracefulQuitAndTwoStepForceQuitConfirmationFlow() {
        let targetPath = "/Users/alice/Work/Archive"
        let driver = RecordingFileLocksmithDriver(stubHolders: Self.makeSampleHolders())
        driver.stubTargets[targetPath] = FileLocksmithResolvedTarget(
            path: targetPath,
            canonicalPath: targetPath,
            displayName: "Archive",
            isDirectory: true
        )
        let controller = FileLocksmithController(driver: driver)

        // Hidden before open: zero scans.
        #expect(!controller.isShown)
        #expect(driver.scanCount == 0)

        controller.inspectPath(targetPath)
        #expect(controller.isShown)
        #expect(driver.scanCount == 1)
        #expect(controller.model.holders.count == 5)

        // 1. Graceful Quit sends terminate and triggers refresh.
        #expect(controller.requestGracefulQuit(pid: 4201) == .terminated)
        #expect(driver.gracefulQuitPIDs == [4201])
        #expect(driver.forceQuitPIDs.isEmpty)
        #expect(driver.scanCount == 2)
        #expect(!controller.model.holders.contains(where: { $0.pid == 4201 }))

        // 2. Two-step Force Quit: first click arms confirmation without sending SIGKILL.
        #expect(controller.requestForceQuit(pid: 4202) == .armedForceConfirm)
        #expect(controller.model.pendingForceConfirmPID == 4202)
        #expect(driver.forceQuitPIDs.isEmpty)

        // Second click on same PID confirms SIGKILL and refreshes locks.
        #expect(controller.requestForceQuit(pid: 4202) == .terminated)
        #expect(controller.model.pendingForceConfirmPID == nil)
        #expect(driver.forceQuitPIDs == [4202])
        #expect(driver.scanCount == 3)

        // Reveal in Finder records the target path.
        controller.revealTarget()
        #expect(driver.revealedPaths == [targetPath])
    }

    @Test func zeroSensitiveDataLoggingNegativeTest() {
        let secretPath = "/Users/alice/ConfidentialClients/ProjectPhoenix/SalarySheet.xlsx"
        let holders = [
            FileLockHolder(
                pid: 5100,
                processName: "SecretEditorApp",
                executablePath: "/Applications/SecretEditorApp.app/Contents/MacOS/SecretEditorApp",
                bundleID: "com.acme.SecretEditorApp",
                isGUIApp: true,
                lockKind: .openFile,
                matchedPathCount: 3,
                isProtected: false
            )
        ]
        let driver = RecordingFileLocksmithDriver(stubHolders: holders, stubScannedCount: 88)
        driver.stubTargets[secretPath] = FileLocksmithResolvedTarget(
            path: secretPath,
            canonicalPath: secretPath,
            displayName: "SalarySheet.xlsx",
            isDirectory: false
        )
        let log = RecordingLogSink()
        let controller = FileLocksmithController(driver: driver, log: log)

        controller.inspectPath(secretPath)
        _ = controller.requestForceQuit(pid: 5100)
        _ = controller.requestForceQuit(pid: 5100)
        controller.hide()

        // Numeric telemetry is present.
        #expect(
            log.lines.contains {
                $0.contains("file_locksmith")
                    && $0.contains("scanned=88")
                    && $0.contains("holders=1")
                    && $0.contains("action=scan")
            }
        )
        #expect(log.lines.contains { $0.contains("action=force_arm") })
        #expect(log.lines.contains { $0.contains("action=force_quit") })
        #expect(log.lines.contains { $0.contains("action=hide") })

        // Negative privacy test: NEVER log file paths, filenames, process names, or bundle IDs.
        let forbiddenTokens = [
            "ConfidentialClients",
            "ProjectPhoenix",
            "SalarySheet",
            "SecretEditorApp",
            "com.acme.SecretEditorApp",
            secretPath,
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
        }
    }

    @Test func liveOverlayZeroPanelWhileHiddenEscAndShutdown() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveFileLocksmithDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false
        )
        defer { liveDriver.tearDown() }

        // Hidden before open: zero NSPanel allocated.
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)

        let model = FileLocksmithModel()
        model.beginScan(targetPath: "/tmp/sample.txt", displayName: "sample.txt", isDirectory: false)
        model.applyScanResult(scannedProcessCount: 25, holders: Self.makeSampleHolders())
        liveDriver.showOrUpdate(snapshot: model.snapshot())

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedRowCount == 5)
        #expect(panel.isFloatingPanel)
        #expect(panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Esc (`cancelOperation`) invokes close callback.
        var closed = false
        panel.onClose = { closed = true }
        panel.cancelOperation(nil)
        #expect(closed)

        // Hide destroys the panel completely.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresFileLocksmithCommandsMenuAndShutdown() throws {
        let scratch = Scratch("file-locksmith-delegate")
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

        let locksmith = try #require(delegate.fileLocksmith)
        #expect(!locksmith.isShown)
        #expect(!delegate.model.isFileLocksmithVisible)
        #expect(delegate.model.fileLocksmithSummary == "File Locksmith")

        // Flash command toggles HUD open and closed.
        delegate.runFlashCommand("file_locksmith")
        #expect(locksmith.isShown)
        #expect(delegate.model.isFileLocksmithVisible)

        delegate.runFlashCommand("file_locksmith")
        #expect(!locksmith.isShown)
        #expect(!delegate.model.isFileLocksmithVisible)

        // `file_locksmith_paste` opens HUD via clipboard inspection command.
        delegate.runFlashCommand("file_locksmith_paste")
        #expect(locksmith.isShown)
        #expect(delegate.model.isFileLocksmithVisible)

        // Menu action toggles closed, then re-opens before shutdown cleanup.
        delegate.menuActions.toggleFileLocksmith()
        #expect(!locksmith.isShown)
        delegate.menuActions.inspectClipboardPathInFileLocksmith()
        #expect(locksmith.isShown)

        delegate.shutdown()
        #expect(delegate.fileLocksmith == nil)
        #expect(!delegate.model.isFileLocksmithVisible)
    }

    @Test func forceQuitDoubleClickCooldownAndCancelPreventAccidentalKill() {
        let targetPath = "/Users/alice/Work/Archive"
        let driver = RecordingFileLocksmithDriver(stubHolders: Self.makeSampleHolders())
        driver.stubTargets[targetPath] = FileLocksmithResolvedTarget(
            path: targetPath,
            canonicalPath: targetPath,
            displayName: "Archive",
            isDirectory: true
        )
        let controller = FileLocksmithController(driver: driver)
        controller.inspectPath(targetPath)

        let t0 = Date(timeIntervalSince1970: 1_765_000_000)
        let cooldown = FileLocksmithMetrics.forceConfirmCooldownSeconds

        // First click arms confirmation; rapid double-click within cooldown must NOT send SIGKILL.
        #expect(controller.requestForceQuit(pid: 4202, now: t0, minDwellSeconds: cooldown) == .armedForceConfirm)
        #expect(
            controller.requestForceQuit(pid: 4202, now: t0.addingTimeInterval(0.1), minDwellSeconds: cooldown)
                == .armedForceConfirm
        )
        #expect(driver.forceQuitPIDs.isEmpty)

        // Cancel clears armed confirmation with zero signals.
        controller.cancelForceQuit()
        #expect(controller.model.pendingForceConfirmPID == nil)
        #expect(driver.forceQuitPIDs.isEmpty)

        // Re-arm and confirm after cooldown elapses -> sends SIGKILL.
        #expect(controller.requestForceQuit(pid: 4202, now: t0, minDwellSeconds: cooldown) == .armedForceConfirm)
        #expect(
            controller.requestForceQuit(
                pid: 4202,
                now: t0.addingTimeInterval(cooldown + 0.1),
                minDwellSeconds: cooldown
            ) == .terminated
        )
        #expect(driver.forceQuitPIDs == [4202])
    }

    @Test func resolveTargetClassifiesSymlinkToDirectoryAsDirectory() throws {
        let scratch = Scratch("file-locksmith-symlink-dir")
        let realDir = scratch.url.appending(path: "real-folder")
        try FileManager.default.createDirectory(at: realDir, withIntermediateDirectories: true)
        let symlinkURL = scratch.url.appending(path: "folder-link")
        try FileManager.default.createSymbolicLink(at: symlinkURL, withDestinationURL: realDir)

        let driver = LiveFileLocksmithDriver(ordersOnScreen: false)
        let resolved = try #require(driver.resolveTarget(symlinkURL.path(percentEncoded: false)))
        #expect(resolved.isDirectory)
        #expect(resolved.canonicalPath.hasSuffix("/real-folder"))
    }
}
