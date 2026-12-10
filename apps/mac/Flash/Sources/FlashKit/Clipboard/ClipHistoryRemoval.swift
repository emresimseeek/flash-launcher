import FlashCore
import Foundation

/// What a delete in the clipboard history removed. The menu bar card and Read Aloud keep their own
/// copy of the latest text clip, and a deleted clip must not live on there.
public enum ClipHistoryRemoval: Sendable, Equatable {
    /// One clip; `text` is its text, or nil when it could not be read before the delete.
    case one(text: String?)
    /// Several clips at once (Clear, Delete Recent) that removed at least one clip. Pinned clips and
    /// clips outside the window stay, so the latest text clip may or may not be among those that went.
    case many

    /// The latest text clip to keep once this removal is done, given the one kept until now.
    /// `newestStored` is the newest text clip the core still holds after the removal (see
    /// `newestStoredText(in:)`), or nil when that is unknown; only a bulk removal looks at it.
    public func latestText(keeping current: String?, newestStored: String? = nil) -> String? {
        guard let current else { return nil }
        switch self {
        case .many:
            // The latest text stays only while the core still holds it as its newest clip, as a
            // pinned clip Clear left does. Any doubt forgets it: a deleted clip must not live on.
            return newestStored == current ? current : nil
        case .one(let text):
            // The watcher keeps the latest text trimmed, so the deleted clip is compared the same way.
            guard let text, text.trimmingCharacters(in: .whitespacesAndNewlines) != current else { return nil }
            return current
        }
    }

    /// The newest text or file-list clip `core` still stores, trimmed as the watcher keeps the latest
    /// text, or nil when the core cannot tell. The core has no call that names its newest clip, and
    /// `{clipboard}` reads exactly that clip. A newer file copy answers with its paths and so forgets
    /// the latest text, which errs on the safe side.
    public static func newestStoredText(in core: any CoreClient) -> String? {
        guard let rendered = try? core.renderSnippet("{clipboard}", request: SnippetRenderRequest()) else {
            return nil
        }
        let text = rendered.text.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? nil : text
    }
}
