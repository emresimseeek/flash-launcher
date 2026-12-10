import AppKit
import CoreGraphics
import Darwin
import Quartz

/// Timing-mode readiness reporting and diagnostic probes (`--probe-quicklook`,
/// `--probe-pasteboard-read`, `--probe-tap`, `--probe-pasteboard`).
@MainActor
public final class ReadyProbe {
    /// Settle waits for the three Quick Look probe phases.
    private static let quickLookBeforeDelay: Duration = .milliseconds(800)
    private static let quickLookShownDelay: Duration = .milliseconds(1500)
    private static let quickLookAfterKeyDelay: Duration = .milliseconds(800)
    /// Polling window and interval for `--probe-pasteboard-read`.
    private static let pasteboardProbeMaxSeconds = 30
    private static let pasteboardProbeInterval: Duration = .seconds(1)

    private let createdAtNanoseconds = uptimeNanoseconds()
    /// Becomes true once `ready` is written: later registrations get their own timing line.
    public private(set) var hasWrittenReady = false

    public init() {}

    func writeReady(
        paths: DataPaths?, controller: LauncherController?, hotkeys: HotKeyCenter?,
        access: PostEventAccess, hub: WatcherHub?, files: FilesHub?,
        consentReader: ConsentReader, services: AppServices, probe: TimingProbe
    ) {
        let status = hotkeys?.lastStatus.map(String.init) ?? "none"
        // Read without prompting: the system prompt comes only when a paste or a lock first needs it.
        let post = access.isGranted ? 1 : 0
        let listen = access.canListen ? 1 : 0
        let runner = paths?.switches.recordsSystemCommands == true ? "record" : "live"
        let watchers = paths?.switches.areWatchersOff == true ? "off" : "on"
        let expand = hub?.isExpandOn == false ? 0 : 1
        let behavior = hub?.privacy.lastBehavior.map(String.init) ?? "-"
        let fileFields = filesReadyFields(paths: paths, files: files)
        probe.write(
            "ready pid=\(getpid()) strategy=\(controller?.strategy.rawValue ?? "A") hotkey=\(status) post=\(post) runner=\(runner) ax=\(listen) keys=\(shippedKeyObserver.rawValue) expand=\(expand) watchers=\(watchers) pb_access=\(behavior) \(fileFields)"
        )
        hasWrittenReady = true
        if paths?.switches.probesTap == true {
            probe.write(probeEventTap())
        }
        let elapsedMilliseconds = (uptimeNanoseconds() - createdAtNanoseconds) / 1_000_000
        services.log.write(.info, "ready in \(elapsedMilliseconds) ms")
        writeProbeLines(paths: paths, consentReader: consentReader, services: services, probe: probe)
        controller?.homeInputsChanged()
        if let file = paths?.switches.probeQuickLook, let controller {
            probeQuickLook(file, controller: controller, services: services, probe: probe)
        }
    }

    /// The ready line's file fields: counts and states only, never a root or a path.
    private func filesReadyFields(paths: DataPaths?, files: FilesHub?) -> String {
        let fda = files?.accessState.rawValue ?? (paths?.switches.isFullDiskAccessDenied == true ? "denied" : "unknown")
        let on = files == nil || files?.isRefused == true ? "off" : "on"
        let priority = files?.priority == .low ? "low" : "normal"
        return
            "fda=\(fda) files=\(on) files_roots=\(files?.roots.count ?? 0) blocked=\(files?.blocked.count ?? 0) ql=\(shippedPreview.rawValue) priority=\(priority)"
    }

    /// Shows `file` in Quick Look over the launcher (Flash not active) and records where the preview
    /// lands and who controls it, then quits. Window numbers and states only.
    private func probeQuickLook(
        _ file: URL, controller: LauncherController, services: AppServices, probe: TimingProbe
    ) {
        controller.show()
        services.scheduler.schedule(after: Self.quickLookBeforeDelay) { [weak self, weak controller] in
            guard let self, let controller else { return }
            self.probeQuickLookBefore(file, controller: controller, services: services, probe: probe)
        }
    }

    private func probeQuickLookBefore(
        _ file: URL, controller: LauncherController, services: AppServices, probe: TimingProbe
    ) {
        probe.write(
            "ql probe before launcher=\(controller.isShown ? 1 : 0) key=\(controller.panel.isKeyWindow ? 1 : 0) hidden_by=\(controller.lastHideReason?.rawValue ?? "-")"
        )
        controller.presentPreview(file)
        services.scheduler.schedule(after: Self.quickLookShownDelay) { [weak self, weak controller] in
            guard let self, let controller else { return }
            self.probeQuickLookShown(controller: controller, services: services, probe: probe)
        }
    }

    private func probeQuickLookShown(
        controller: LauncherController, services: AppServices, probe: TimingProbe
    ) {
        let preview = QLPreviewPanel.sharedPreviewPanelExists() ? QLPreviewPanel.shared() : nil
        let above = isPreviewAboveLauncher(preview: preview, launcher: controller.panel)
        probe.write(
            "ql probe shown=\(preview?.isVisible == true ? 1 : 0) above=\(above ? 1 : 0) key=\(preview?.isKeyWindow == true ? 1 : 0) launcher=\(controller.isShown ? 1 : 0) launcher_key=\(controller.panel.isKeyWindow ? 1 : 0) hidden_by=\(controller.lastHideReason?.rawValue ?? "-") active=\(NSApp.isActive ? 1 : 0) controller=\(controller.previewControllerName())"
        )
        preview?.makeKey()
        services.scheduler.schedule(after: Self.quickLookAfterKeyDelay) { [weak self, weak controller] in
            guard let self, let controller else { return }
            self.probeQuickLookAfterKey(preview: preview, controller: controller, services: services, probe: probe)
        }
    }

    private func probeQuickLookAfterKey(
        preview: QLPreviewPanel?, controller: LauncherController, services: AppServices, probe: TimingProbe
    ) {
        probe.write(
            "ql probe after_key key=\(preview?.isKeyWindow == true ? 1 : 0) launcher=\(controller.isShown ? 1 : 0) controller=\(controller.previewControllerName())"
        )
        controller.quickLook.close()
        probe.flush()
        services.terminate()
    }

    private func isPreviewAboveLauncher(preview: QLPreviewPanel?, launcher: NSWindow) -> Bool {
        let order = (CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? [])
            .compactMap { $0[kCGWindowNumber as String] as? Int }
        guard let previewNumber = preview?.windowNumber,
            let previewIndex = order.firstIndex(of: previewNumber),
            let launcherIndex = order.firstIndex(of: launcher.windowNumber)
        else { return false }
        // The window list runs front to back.
        return previewIndex < launcherIndex
    }

    /// The timing-mode lines that read permission states without asking for anything: which
    /// commands will meet an Automation prompt, and how the clipboard may be read.
    private func writeProbeLines(
        paths: DataPaths?, consentReader: ConsentReader, services: AppServices, probe: TimingProbe
    ) {
        guard probe.isEnabled else { return }
        consentReader.probeLine { line in
            probe.write(line)
        }
        if paths?.switches.probesPasteboard == true {
            let readBehavior = services.pasteboardBehavior
            DispatchQueue.global(qos: .utility).async {
                let behavior = readBehavior()
                Task { @MainActor in
                    probe.write("pasteboard behavior=\(behavior)")
                }
            }
        }
    }

    /// Timing mode only: the welcome window's one deliberate read, then the access behaviour every
    /// second for 30 s, and whether a window of another process appeared (an alert would be one).
    func probePasteboardRead(pasteboard: WelcomeClipboard, services: AppServices, probe: TimingProbe) {
        let windowsBefore = otherProcessWindowCount()
        let before = pasteboard.accessBehavior
        _ = pasteboard.readOnce()
        var after = pasteboard.accessBehavior
        var seconds = 0
        func poll() {
            after = pasteboard.accessBehavior
            seconds += 1
            if after != before || seconds >= Self.pasteboardProbeMaxSeconds {
                let alert = otherProcessWindowCount() > windowsBefore ? 1 : 0
                probe.write("probe read before=\(before) after=\(after) alert_window=\(alert)")
                return
            }
            services.scheduler.schedule(after: Self.pasteboardProbeInterval) { poll() }
        }
        services.scheduler.schedule(after: Self.pasteboardProbeInterval) { poll() }
    }
}

/// On-screen windows of other processes, for the probe that looks for a system alert.
@MainActor
func otherProcessWindowCount() -> Int {
    let own = getpid()
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return list.filter { ($0[kCGWindowOwnerPID as String] as? pid_t) != own }.count
}
