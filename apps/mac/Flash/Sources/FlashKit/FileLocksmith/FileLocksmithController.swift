import Foundation

/// Coordinates `FileLocksmithModel` and `FileLocksmithDriver` with strict safety, privacy, and
/// zero-idle guarantees: never runs scans while hidden, enforces the protected-process shield,
/// requires two-step confirmation before `SIGKILL`, and logs only numeric telemetry.
@MainActor
public final class FileLocksmithController {
    public let model: FileLocksmithModel
    private let driver: any FileLocksmithDriver
    private let log: LogSink?
    private var resolvedTarget: FileLocksmithResolvedTarget?
    private var scanGeneration: UInt64 = 0

    /// Invoked whenever HUD visibility, scan state, holders, or action status changes.
    public var onStateChange: (@MainActor (FileLocksmithSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status banner (never contains file paths or process names).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: FileLocksmithModel = FileLocksmithModel(),
        driver: any FileLocksmithDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onPickTarget = { [weak self] in self?.chooseAndInspectTarget() }
        driver.onDropTargetPath = { [weak self] path in self?.inspectPath(path) }
        driver.onPastePath = { [weak self] in self?.inspectClipboardPath() }
        driver.onRefresh = { [weak self] in self?.refresh() }
        driver.onGracefulQuit = { [weak self] pid in _ = self?.requestGracefulQuit(pid: pid) }
        driver.onForceQuit = { [weak self] pid in
            _ = self?.requestForceQuit(pid: pid, minDwellSeconds: FileLocksmithMetrics.forceConfirmCooldownSeconds)
        }
        driver.onCancelForceQuit = { [weak self] in self?.cancelForceQuit() }
        driver.onRevealTarget = { [weak self] in self?.revealTarget() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the File Locksmith HUD open or closed.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Opens the File Locksmith HUD without starting any background scan until a target is chosen.
    public func show() {
        model.markShown()
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Opens the HUD (if hidden) and inspects `rawPath` for processes holding locks on it.
    public func inspectPath(_ rawPath: String) {
        model.markShown()
        guard let target = driver.resolveTarget(rawPath) else {
            resolvedTarget = nil
            scanGeneration &+= 1
            model.markTargetMissing()
            let snap = model.snapshot()
            driver.showOrUpdate(snapshot: snap)
            emit(snap, action: "target_missing")
            return
        }
        startScan(for: target, action: "scan")
    }

    /// Prompts the user with `NSOpenPanel` and inspects the selected file or folder.
    public func chooseAndInspectTarget() {
        guard let picked = driver.chooseTargetPath() else { return }
        inspectPath(picked)
    }

    /// Reads a file URL or path string from the clipboard and inspects it.
    public func inspectClipboardPath() {
        model.markShown()
        guard let path = driver.readClipboardPath() else {
            model.setStatus("Clipboard does not contain a file path")
            let snap = model.snapshot()
            driver.showOrUpdate(snapshot: snap)
            emit(snap, action: "clipboard_empty")
            return
        }
        inspectPath(path)
    }

    /// Re-runs the lock scan on the currently inspected target.
    public func refresh() {
        guard driver.isShown, let target = resolvedTarget else { return }
        startScan(for: target, action: "refresh")
    }

    /// Requests graceful termination (`terminate()` / `SIGTERM`) for an unprotected holder.
    @discardableResult
    public func requestGracefulQuit(pid: Int32) -> FileLocksmithTerminationOutcome {
        guard let holder = model.holder(for: pid) else {
            return .notFound
        }
        if holder.isProtected {
            model.cancelForceConfirm()
            model.setStatus("Protected system process cannot be terminated")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "protected_blocked")
            return .protectedProcess
        }
        model.cancelForceConfirm()
        let ok = driver.terminateProcess(pid: pid, force: false)
        if ok {
            model.setStatus("Sent Quit request; refreshing locks...")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "quit")
            if let target = resolvedTarget, driver.isShown {
                startScan(for: target, action: "refresh")
            }
            return .terminated
        }
        model.setStatus("Process could not be quit gracefully")
        let snap = model.snapshot()
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "quit_failed")
        return .failed
    }

    /// Two-step explicit confirmation flow for `Force Quit` (`SIGKILL`).
    /// First call arms confirmation without sending a signal; second call for the same PID sends `SIGKILL`
    /// once `minDwellSeconds` has elapsed.
    @discardableResult
    public func requestForceQuit(
        pid: Int32,
        now: Date = Date(),
        minDwellSeconds: TimeInterval = 0
    ) -> FileLocksmithTerminationOutcome {
        let decision = model.consumeForceQuitConfirmation(for: pid, now: now, minDwellSeconds: minDwellSeconds)
        switch decision {
        case .notFound:
            return .notFound
        case .protectedProcess:
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "protected_blocked")
            return .protectedProcess
        case .armedForceConfirm:
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "force_arm")
            return .armedForceConfirm
        case .terminated:
            let ok = driver.terminateProcess(pid: pid, force: true)
            if ok {
                model.setStatus("Force-quit sent; refreshing locks...")
                let snap = model.snapshot()
                if driver.isShown {
                    driver.showOrUpdate(snapshot: snap)
                }
                emit(snap, action: "force_quit")
                if let target = resolvedTarget, driver.isShown {
                    startScan(for: target, action: "refresh")
                }
                return .terminated
            }
            model.setStatus("Force-quit failed for that process")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "force_quit_failed")
            return .failed
        case .failed:
            return .failed
        }
    }

    /// Cancels any armed Force Quit confirmation without sending a signal.
    public func cancelForceQuit() {
        guard model.pendingForceConfirmPID != nil else { return }
        model.cancelForceConfirm()
        model.setStatus("Force-quit canceled")
        let snap = model.snapshot()
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "force_cancel")
    }

    /// Reveals the currently inspected file or folder in Finder.
    public func revealTarget() {
        guard let target = resolvedTarget else { return }
        driver.revealInFinder(target.path)
        let snap = model.snapshot()
        emit(snap, action: "reveal")
    }

    /// Closes the HUD, invalidates any in-flight scan, destroys the panel, and clears references.
    public func hide() {
        scanGeneration &+= 1
        resolvedTarget = nil
        driver.hide()
        model.clearAndHide()
        let snap = model.snapshot()
        emit(snap, action: "hide")
    }

    /// Unconditionally tears down the panel, cancels stale scans, and clears callbacks on shutdown.
    public func shutdown() {
        scanGeneration &+= 1
        resolvedTarget = nil
        driver.onPickTarget = nil
        driver.onDropTargetPath = nil
        driver.onPastePath = nil
        driver.onRefresh = nil
        driver.onGracefulQuit = nil
        driver.onForceQuit = nil
        driver.onCancelForceQuit = nil
        driver.onRevealTarget = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearAndHide()
        onStateChange = nil
        onStatus = nil
    }

    private func startScan(for target: FileLocksmithResolvedTarget, action: String) {
        resolvedTarget = target
        scanGeneration &+= 1
        let gen = scanGeneration
        model.beginScan(
            targetPath: target.path,
            displayName: target.displayName,
            isDirectory: target.isDirectory
        )
        let pendingSnap = model.snapshot()
        driver.showOrUpdate(snapshot: pendingSnap)

        driver.scanLockHolders(for: target) { [weak self] result in
            guard let self, self.scanGeneration == gen, self.driver.isShown else { return }
            self.model.applyScanResult(
                scannedProcessCount: result.scannedProcessCount,
                holders: result.holders
            )
            let finishedSnap = self.model.snapshot()
            self.driver.showOrUpdate(snapshot: finishedSnap)
            self.emit(finishedSnap, action: action)
        }
    }

    private func emit(_ snap: FileLocksmithSnapshot, action: String) {
        log?.write(
            .info,
            "file_locksmith scanned=\(snap.scannedProcessCount) holders=\(snap.holders.count) action=\(action)"
        )
        onStateChange?(snap, action)
    }
}
