import AppKit
import FlashCore

/// In-memory cache and async loader state for the Clipboard History split-pane preview.
@MainActor
final class ClipboardPreviewCoordinator {
    private let queue = DispatchQueue(label: "flash.clipboard.preview", qos: .userInitiated)
    private var generation: UInt64 = 0
    private var cache: [String: ClipboardPreviewContent] = [:]
    private var cacheOrder: [String] = []
    private var appNames: [String: String] = [:]
    private var appIcons: [String: NSImage] = [:]

    func clearCache() {
        generation &+= 1
        cache.removeAll()
        cacheOrder.removeAll()
    }

    func cached(for id: String) -> ClipboardPreviewContent? {
        cache[id]
    }

    func store(_ preview: ClipboardPreviewContent, for id: String) {
        cache[id] = preview
        cacheOrder.removeAll { $0 == id }
        cacheOrder.append(id)
        while cacheOrder.count > ClipboardPreviewMetrics.maxCacheEntries {
            let evicted = cacheOrder.removeFirst()
            cache.removeValue(forKey: evicted)
        }
    }

    func nextGeneration() -> UInt64 {
        generation &+= 1
        return generation
    }

    func isCurrent(_ token: UInt64) -> Bool {
        generation == token
    }

    func resolveAppInfo(_ raw: String?) -> (name: String?, icon: NSImage?) {
        guard let raw, !raw.isEmpty else { return (nil, nil) }
        if let cached = appNames[raw] {
            return (cached, appIcons[raw])
        }
        // Bundle identifiers contain dots; resolve to the app's localized display name and icon once.
        let resolved: String
        var icon: NSImage?
        if raw.contains("."), let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: raw) {
            resolved = FileManager.default.displayName(atPath: url.path)
                .replacingOccurrences(of: ".app", with: "")
            let rawIcon = NSWorkspace.shared.icon(forFile: url.path)
            rawIcon.size = NSSize(
                width: ClipboardPreviewMetrics.infoIconSize,
                height: ClipboardPreviewMetrics.infoIconSize)
            icon = rawIcon
        } else {
            resolved = raw
        }
        appNames[raw] = resolved
        if let icon { appIcons[raw] = icon }
        return (resolved, icon)
    }

    func resolveAppName(_ raw: String?) -> String? {
        resolveAppInfo(raw).name
    }

    func load(
        id: String,
        token: UInt64,
        core: any CoreClient,
        homeFolder: String,
        completion: @escaping @MainActor (UInt64, String, ClipPayload?, Data?) -> Void
    ) {
        queue.async {
            let payload = try? core.clipPayload(id: id)
            let imageData: Data?
            if let path = payload?.imagePath, !path.isEmpty {
                imageData = try? Data(contentsOf: URL(fileURLWithPath: path))
            } else {
                imageData = nil
            }
            DispatchQueue.main.async {
                completion(token, id, payload, imageData)
            }
        }
    }
}

extension LauncherController {
    /// Refills the tag entries of the clipboard filter pop-up from the per-app tag rules; read on
    /// each entry into the scope so a rule added in Settings shows up without a relaunch.
    func loadClipTags() {
        let rules = core?.stringMapSetting("clipboard_history.app_tags") ?? [:]
        content.setClipTags(ClipTagFilter.tags(fromAppTags: rules))
        // Re-entering the scope keeps a picked tag; the rebuilt pop-up must still show it.
        if !session.tagFilter.isEmpty {
            content.selectClipTag(session.tagFilter)
        }
    }

    /// Updates the Clipboard History split-pane right card for the currently selected clip row.
    func refreshClipboardPreview() {
        guard session.scope == .clipboard,
            session.rowCount > 0,
            !session.isUnselected,
            let block = session.block,
            let row = block.row(at: session.selection)
        else {
            _ = clipboardPreviewCoordinator.nextGeneration()
            content.clipboardPreview.clear()
            return
        }

        let fallback = ClipboardPreviewContent.placeholder(title: row.title, subtitle: row.subtitle)
        guard row.kind == ResultRow.clipKind else {
            _ = clipboardPreviewCoordinator.nextGeneration()
            content.clipboardPreview.show(fallback)
            return
        }

        let clipID = session.selectedItemKey().flatMap(Self.clipID(fromItemKey:))
        if let clipID, let cached = clipboardPreviewCoordinator.cached(for: clipID) {
            _ = clipboardPreviewCoordinator.nextGeneration()
            content.clipboardPreview.show(cached)
            return
        }

        content.clipboardPreview.show(fallback)

        guard let clipID, let core else { return }
        let token = clipboardPreviewCoordinator.nextGeneration()
        let home = homeFolder
        let rowSubtitle = row.subtitle
        clipboardPreviewCoordinator.load(id: clipID, token: token, core: core, homeFolder: home) {
            [weak self] doneToken, doneID, payload, imageData in
            guard let self,
                self.session.scope == .clipboard,
                self.clipboardPreviewCoordinator.isCurrent(doneToken)
            else { return }
            guard let payload else { return }
            let image = imageData.flatMap(NSImage.init(data:))
            let appInfo = self.clipboardPreviewCoordinator.resolveAppInfo(payload.sourceApp)
            let copiedAgo = Self.extractCopiedAge(from: rowSubtitle)
            let preview = ClipboardPreviewContent.make(
                payload: payload,
                sourceName: appInfo.name,
                sourceIcon: appInfo.icon,
                copiedAgo: copiedAgo,
                image: image,
                homeFolder: home)
            self.clipboardPreviewCoordinator.store(preview, for: doneID)
            self.content.clipboardPreview.show(preview)
        }
    }

    private static func extractCopiedAge(from subtitle: String) -> String {
        let trimmed = subtitle.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        for sep in [" \u{2022} ", " \u{00B7} "] {
            if let range = trimmed.range(of: sep, options: .backwards) {
                return String(trimmed[range.upperBound...]).trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return trimmed
    }

    /// Evicts cached clipboard preview contents when the panel hides or leaves the clipboard scope.
    func clearClipboardPreviewCache() {
        clipboardPreviewCoordinator.clearCache()
        content.clipboardPreview.clear()
    }
}
