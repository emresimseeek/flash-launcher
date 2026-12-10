import AppKit
import FlashCore
import Foundation

/// Routes incoming `flash://` URLs from `NSApplicationDelegate.application(_:open:)` to the core
/// and launcher controller. Holds the last URL if it arrived before the core finished starting.
@MainActor
public final class LinkHandler {
    private var pendingURL: URL?

    public init() {}

    /// Handles one batch of incoming URLs: only the last opens, and any skipped URLs are counted
    /// in the log (never logging URL text, query, or item keys).
    public func handle(
        urls: [URL],
        core: CoreClient?,
        controller: LauncherController?,
        log: LogSink
    ) {
        guard let last = urls.last else { return }
        if urls.count > 1 {
            log.write(.info, "link batch: skipped \(urls.count - 1) earlier urls")
        }
        guard let controller else {
            pendingURL = last
            return
        }
        open(url: last, core: core, controller: controller, log: log)
    }

    /// Delivers a URL that arrived before the core and controller finished starting.
    public func flushPending(core: CoreClient?, controller: LauncherController?, log: LogSink) {
        guard let url = pendingURL, let controller else { return }
        pendingURL = nil
        open(url: url, core: core, controller: controller, log: log)
    }

    private func open(url: URL, core: CoreClient?, controller: LauncherController, log: LogSink) {
        guard let core else {
            log.write(.error, "link failed: core unavailable")
            controller.showLinkRefused()
            return
        }
        let parsed: FlashLink
        do {
            parsed = try core.parseLink(url.absoluteString)
        } catch {
            log.write(.info, "link refused: \(error.kind)")
            controller.showLinkRefused()
            return
        }
        switch parsed.kind {
        case .item:
            do {
                let block = try core.linkItemRowBlock(itemKey: parsed.itemKey, text: parsed.text)
                log.write(.info, "link=item")
                controller.openItemLink(block)
            } catch {
                log.write(.info, "link=item failed: \(error.kind)")
                controller.showLinkRefused()
            }
        case .search:
            let scope: SessionScope = parsed.scope == .files ? .files : .root
            log.write(.info, "link=search scope=\(parsed.scope == .files ? "files" : "root")")
            controller.openSearchLink(scope: scope, text: parsed.text)
        }
    }
}

extension AppDelegate {
    /// Handles `flash://` URLs opened by LaunchServices or `NSWorkspace.open(_:withApplicationAt:...)`.
    public func application(_ application: NSApplication, open urls: [URL]) {
        linkHandler.handle(urls: urls, core: core, controller: controller, log: services.log)
    }

    func wireLinks(controller: LauncherController) {
        controller.onCopy = { [weak self] text in self?.services.pasteboard.copy(text) }
        controller.onCopyMarked = { [weak self] text in self?.services.pasteboard.copyMarked(text) }
    }

    func flushPendingLink() {
        linkHandler.flushPending(core: core, controller: controller, log: services.log)
    }
}
