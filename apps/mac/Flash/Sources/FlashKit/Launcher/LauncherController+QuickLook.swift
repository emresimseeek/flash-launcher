import AppKit
import FlashCore
import Quartz

// MARK: files and Quick Look

extension LauncherController {
    /// The one way the launcher and its session look at a file (open failures, cloud files).
    public var diskStat: DiskStat {
        get { session.diskStat }
        set { session.diskStat = newValue }
    }

    /// The files scope's lines for an empty query: the index line (failed > full > the state, the
    /// menu's order without the stream line, which the scope does not show), then what is not
    /// searched.
    var filesEmptyText: String {
        var lines: [String] = []
        if hasFilesFailed {
            lines.append(FilesLine.failed.text(scanned: 0))
        } else if filesStatus?.isTruncated == true {
            lines.append(FilesLine.full.text(scanned: 0))
        } else {
            switch filesStatus?.state {
            case .ready?: lines.append("Type to search your files and folders")
            case .scanning?: lines.append("Finding your files…")
            default: lines.append("File search isn't ready yet")
            }
        }
        if isFilesAccessDenied {
            lines.append(
                "Desktop, Documents and Downloads are not searched: allow Full Disk Access in Settings > Files")
        }
        return lines.joined(separator: "\n")
    }

    /// The file URL to preview for `row`; nil for any row that is not a file or folder.
    func previewURL(_ row: ResultRow?) -> URL? {
        guard let row, row.isFileOrFolder || row.kind == ResultRow.screenshotKind, !row.iconKey.isEmpty else {
            return nil
        }
        return URL(filePath: row.iconKey)
    }

    /// Cmd+Y on a file row. A blocked path is never touched, and a cloud file that is not
    /// downloaded is never previewed: the preview would start its download.
    func toggleQuickLook(_ row: ResultRow) {
        guard let url = previewURL(row) else { return }
        if quickLook.isOpen {
            quickLook.close()
            return
        }
        if let refusal = previewRefusal(row.iconKey) {
            onActionStatus?(refusal)
            return
        }
        presentPreview(url)
    }

    /// Why `path` may not be previewed, checked as Cmd+Y checks it: blocked first, before the lstat.
    func previewRefusal(_ path: String) -> String? {
        if isBlockedPath(path) { return FileActionText.blocked }
        if diskStat.lstat(path)?.isDataless == true { return FileActionText.notDownloaded }
        return nil
    }

    /// The selection moved or a new block arrived while the preview is open: the new row passes
    /// Cmd+Y's checks or the preview closes with Cmd+Y's line, so moving onto a cloud file never
    /// starts its download. A row that is no file closes it.
    func followPreview() {
        guard quickLook.isOpen else { return }
        let row = session.selectedRow
        guard let url = previewURL(row), let path = row?.iconKey else {
            quickLook.follow(nil)
            return
        }
        // A block that keeps the selected file previews it already; checking again would lstat
        // on every block.
        if url == quickLook.url { return }
        if let refusal = previewRefusal(path) {
            quickLook.close()
            onActionStatus?(refusal)
            return
        }
        quickLook.follow(url)
        probe.write("ql follow row=\(session.selection)")
    }

    /// Opens or closes the preview of `url` over the launcher. Ordering the preview in takes the key
    /// from the launcher, so the launcher takes it back: its field must keep typing.
    public func presentPreview(_ url: URL) {
        watchClicksElsewhere()
        if !quickLook.isOpen, !NSApp.isActive {
            // The preview can make Flash the active app; the app that was in front gets the keys
            // back when the launcher hides.
            reactivateAfterPreview = NSWorkspace.shared.frontmostApplication
            if shippedPreview == .activating { NSApp.activate() }
        }
        quickLook.toggle(url)
        if quickLook.isOpen, isShown {
            panel.makeKey()
        } else {
            stopWatchingClicks()
        }
        // The row's index, never its name: the real-app steps read which row the preview shows.
        probe.write("ql shown=\(quickLook.isOpen ? 1 : 0) key=\(quickLook.isKey ? 1 : 0) row=\(session.selection)")
    }

    func previewKey(_ key: QuickLookController.PreviewKey) {
        switch key {
        case .escape, .toggle:
            quickLook.close()
            panel.makeKey()
        case .up:
            session.moveSelection(by: -1)
        case .down:
            session.moveSelection(by: 1)
        }
    }

    /// Closes the preview of a hidden launcher, then again on a short beat while it is still on
    /// screen: it animates out and can take the key the launcher leaves, so one close may not take.
    func closePreviewUntilGone(tries: Int) {
        previewCloseWork?.cancel()
        previewCloseWork = nil
        guard !isShown, quickLook.isOpen, tries > 0 else { return }
        if tries == 1 {
            quickLook.forceClose()
        } else {
            quickLook.close()
        }
        // Whether the close took, per beat: the real-app step reads it when a preview outlives
        // the launcher.
        probe.write("ql close tries_left=\(tries) open=\(quickLook.isOpen ? 1 : 0)")
        previewCloseWork = scheduler.schedule(after: Self.previewCloseBeat) { [weak self] in
            self?.closePreviewUntilGone(tries: tries - 1)
        }
    }

    /// Observes another app taking the front (Cmd+Tab, a click, its own hotkey) and hides the
    /// launcher when that happens.
    private func observeOtherAppActivation() {
        guard activationObserver == nil else { return }
        activationObserver = notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            let other = app.map { $0.processIdentifier != getpid() } ?? true
            MainActor.assumeIsolated {
                if other { self?.hide(.resignKey) }
            }
        }
    }

    /// A click in another app while the preview is open hides both, as a click there hides the
    /// launcher alone. The monitor sees only other apps' events, and only while the preview is open.
    func watchClicksElsewhere() {
        observeOtherAppActivation()
        guard clickMonitor == nil else { return }
        clickMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) {
            [weak self] _ in
            MainActor.assumeIsolated { self?.hide(.resignKey) }
        }
    }

    /// Who the system preview asks for its items and keys: the launcher, the app delegate, other
    /// or none. Names only, for the timing log.
    func previewControllerName() -> String {
        guard QLPreviewPanel.sharedPreviewPanelExists(),
            let current = QLPreviewPanel.shared().currentController as AnyObject?
        else { return "none" }
        if current === panel { return "launcher" }
        if current === NSApp.delegate { return "app" }
        return "other"
    }

    func stopWatchingClicks() {
        if let clickMonitor { NSEvent.removeMonitor(clickMonitor) }
        clickMonitor = nil
        if let activationObserver { notificationCenter.removeObserver(activationObserver) }
        activationObserver = nil
    }
}
