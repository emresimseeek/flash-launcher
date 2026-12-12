import AppKit
import FlashCore

/// The tags a clip can carry. The core only adds tags on capture (per-app rules plus `json`) and
/// has no listing call, so the filter offers what those rules can produce.
public enum ClipTagFilter {
    /// The tag the core puts on every valid JSON text clip.
    public static let jsonTag = "json"

    /// Tags from `clipboard_history.app_tags` values (comma-separated) plus `json`, deduplicated
    /// case-insensitively the way the core matches them, and sorted for a stable menu.
    public static func tags(fromAppTags rules: [String: String]) -> [String] {
        var out: [String] = []
        let orderedValues = rules.keys.sorted().compactMap { rules[$0] }
        let candidates = orderedValues.flatMap { $0.split(separator: ",") }.map(String.init) + [jsonTag]
        for raw in candidates {
            let tag = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !tag.isEmpty, !out.contains(where: { $0.caseInsensitiveCompare(tag) == .orderedSame }) else {
                continue
            }
            out.append(tag)
        }
        return out.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }
}

extension PanelContentView {
    /// Puts `tags` under the kind entries of the clipboard filter pop-up. A kind entry still sits at
    /// its `ClipKindFilter` index, so Tab cycling and `selectedClipKinds` keep working.
    public func setClipTags(_ tags: [String]) {
        let kindCount = ClipKindFilter.allCases.count
        while kindFilter.numberOfItems > kindCount {
            kindFilter.removeItem(at: kindCount)
        }
        guard !tags.isEmpty else { return }
        kindFilter.menu?.addItem(.separator())
        // addItem(withTitle:) gives the entry the pop-up's own target and action, which a bare
        // NSMenuItem would lack.
        for tag in tags {
            kindFilter.addItem(withTitle: "#\(tag)")
            kindFilter.lastItem?.representedObject = tag
        }
    }

    /// Shows `tag` as the pop-up's choice; no change when it is not listed.
    public func selectClipTag(_ tag: String) {
        let index = kindFilter.itemArray.firstIndex { ($0.representedObject as? String) == tag }
        if let index { kindFilter.selectItem(at: index) }
    }

    /// The tag of the picked pop-up entry, or nil for a kind entry.
    public var pickedClipTag: String? {
        kindFilter.selectedItem?.representedObject as? String
    }
}
