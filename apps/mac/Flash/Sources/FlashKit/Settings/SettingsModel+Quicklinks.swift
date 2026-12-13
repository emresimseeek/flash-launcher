import AppKit
import FlashCore

extension SettingsModel {
    public func addQuicklink(name: String, url: String) {
        putQuicklink(id: nil, name: name, link: url, openWith: "", tags: "")
    }

    public func updateQuicklink(id: Int64, name: String, url: String) {
        putQuicklink(id: id, name: name, link: url, openWith: "", tags: "")
    }

    public func putQuicklink(
        id: Int64?, name: String, link: String, openWith: String, tags: String, opensInFlash: Bool = false,
        preferExistingTab: Bool = false
    ) {
        write(.quicklink) { () throws(FlashError) in
            _ = try core.putQuicklink(
                QuicklinkInput(
                    id: id ?? 0, name: name, link: link, openWith: openWith, tags: TagText.toCore(tags),
                    opensInFlash: opensInFlash, preferExistingTab: preferExistingTab))
        }
        reloadQuicklinks()
    }

    public func takePendingQuicklinkDraft() -> QuicklinkDraft? {
        let draft = pendingQuicklinkDraft
        pendingQuicklinkDraft = nil
        return draft
    }

    public func openWithApps(for link: String) -> [OpenWithOption] {
        guard let target = try? core.linkTarget(link) else { return [] }
        let url: URL? =
            switch target.kind {
            case .url: URL(string: target.target)
            case .path: URL(filePath: target.target)
            }
        guard let url else { return [] }
        let appURLs = NSWorkspace.shared.urlsForApplications(toOpen: url)
        var seen: Set<String> = []
        var options: [OpenWithOption] = []
        for appURL in appURLs {
            guard let bundle = Bundle(url: appURL), let id = bundle.bundleIdentifier, seen.insert(id).inserted else {
                continue
            }
            let display =
                (bundle.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String)
                ?? (bundle.object(forInfoDictionaryKey: "CFBundleName") as? String)
                ?? appURL.deletingPathExtension().lastPathComponent
            options.append(OpenWithOption(stableID: id, name: display))
        }
        return options.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    public func removeQuicklink(id: Int64) {
        write(.quicklink) { () throws(FlashError) in try core.removeQuicklink(id: id) }
        reloadQuicklinks()
    }

    public func hasQuicklinkPreset(_ preset: QuicklinkPreset) -> Bool {
        quicklinks.contains { $0.urlTemplate == preset.link }
    }

    public func addQuicklinkPreset(_ preset: QuicklinkPreset) {
        guard !hasQuicklinkPreset(preset) else { return }
        addQuicklink(name: preset.name, url: preset.link)
    }
}

/// Curated one-click Quicklink templates shown in Settings > Quicklinks.
public struct QuicklinkPreset: Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let link: String
    public let summary: String

    public init(id: String, name: String, link: String, summary: String) {
        self.id = id
        self.name = name
        self.link = link
        self.summary = summary
    }

    public static let openWithoutPaywall = QuicklinkPreset(
        id: "open_without_paywall",
        name: "Open Without Paywall",
        link: "https://archive.today/newest/{query}",
        summary: "Loads the newest archived snapshot of a paywalled article URL (!archive)."
    )

    public static let all: [QuicklinkPreset] = [.openWithoutPaywall]
}
