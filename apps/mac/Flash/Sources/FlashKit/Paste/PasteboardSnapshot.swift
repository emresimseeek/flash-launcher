import AppKit
import FlashCore

/// One pasteboard item as saved: the types Flash knows and every marker type, verbatim.
public struct SavedItem: Equatable, Sendable {
    public var entries: [(type: String, data: Data)]

    public init(entries: [(type: String, data: Data)]) {
        self.entries = entries
    }

    public static func == (lhs: SavedItem, rhs: SavedItem) -> Bool {
        lhs.entries.map(\.type) == rhs.entries.map(\.type) && lhs.entries.map(\.data) == rhs.entries.map(\.data)
    }
}

/// The general pasteboard as the paste service uses it; a fake in the tests.
@MainActor
public protocol PasteboardAccess: AnyObject {
    /// `NSPasteboard.AccessBehavior` as its raw number; reading it reads no content.
    var accessBehavior: Int { get }
    var changeCount: Int { get }
    /// Every item, each with only the types `keep` accepts; nil when the total passes `limit`.
    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]?
    /// Clears the pasteboard, writes `text` with `markers` (empty data each) as one item, and
    /// returns the change count once the write is in.
    func write(_ text: String, markers: [String]) -> Int
    /// Clears the pasteboard, writes `items` back and returns the change count once they are in.
    @discardableResult
    func restore(_ items: [SavedItem]) -> Int
    /// A copy the user asked for: plain text, unmarked, so a clipboard history records it.
    func copy(_ text: String)
    /// Copies plain text marked as Flash's own write on this device only so clipboard history
    /// skips it (for example Copy Link).
    func copyMarked(_ text: String)
    /// Copies `text` marked confidential (`org.nspasteboard.ConcealedType`) and Flash-owned on
    /// this device only (`.currentHostOnly`), returning the resulting `changeCount`.
    func copyConcealed(_ text: String) -> Int
    /// Empties the pasteboard and returns the new `changeCount`.
    @discardableResult
    func clearContents() -> Int
    /// Copies a file URL to the pasteboard, unmarked.
    func copyFile(_ path: String)
    /// Copies raw image data under a UTI type identifier (`public.png`, `com.compuserve.gif`,
    /// `public.jpeg`, `public.tiff`), unmarked.
    func copyImageData(_ data: Data, typeIdentifier: String)
    /// Writes raw image data transiently in a single item (`currentHostOnly` when marked) and returns
    /// the new `changeCount`.
    func writeImageData(_ data: Data, typeIdentifier: String, markers: [String]) -> Int
    /// Writes every format of a clip, unmarked; nil when its file is gone and nothing was written.
    func writeClip(_ clip: ClipPayload) -> Int?
    /// Writes every format of a clip marked as Flash's own transient write on this host only.
    func writeClipUnrecorded(_ clip: ClipPayload) -> Int?
    /// Writes one chosen format of a clip (`rtf`, `html`, `html_source`, `paths`), unmarked.
    func writeClipAs(_ clip: ClipPayload, format: String) -> Int?
    /// Whether the pasteboard holds at least one item with at least one type.
    func hasAnyItemWithTypes() -> Bool
    /// The plain-text string (`.string`) and the list of all type identifiers on the pasteboard.
    func readPlainTextAndTypes() -> (text: String?, types: [String])
}

extension PasteboardAccess {
    public func copyMarked(_ text: String) {
        copy(text)
    }

    public func copyConcealed(_ text: String) -> Int {
        copy(text)
        return changeCount
    }
    @discardableResult
    public func clearContents() -> Int { changeCount }
    public func copyFile(_ path: String) {}
    public func copyImageData(_ data: Data, typeIdentifier: String) {}
    public func writeImageData(_ data: Data, typeIdentifier: String, markers: [String]) -> Int { changeCount }
    public func writeClipUnrecorded(_ clip: ClipPayload) -> Int? { writeClip(clip) }
    public func writeClipAs(_ clip: ClipPayload, format: String) -> Int? { writeClip(clip) }
    public func hasAnyItemWithTypes() -> Bool { false }
    public func readPlainTextAndTypes() -> (text: String?, types: [String]) { (nil, []) }
}

/// The types a snapshot keeps besides the markers.
public let knownPasteboardTypes: Set<String> = [
    NSPasteboard.PasteboardType.string.rawValue, NSPasteboard.PasteboardType.rtf.rawValue,
    NSPasteboard.PasteboardType.html.rawValue, NSPasteboard.PasteboardType.png.rawValue,
    NSPasteboard.PasteboardType.tiff.rawValue, NSPasteboard.PasteboardType.fileURL.rawValue,
    NSPasteboard.PasteboardType.URL.rawValue,
]

/// The marker types of password managers and clipboard tools. A saved secret must come back with
/// its marker, or another clipboard manager would record it once restored.
public let legacyMarkerTypes: Set<String> = [
    "com.agilebits.onepassword", "de.petermaurer.TransientPasteboardType", "com.typeit4me.clipping",
    "Pasteboard generator type", "net.antelle.keeweb",
]

/// Whether a snapshot keeps `type`.
public func snapshotKeeps(_ type: String) -> Bool {
    knownPasteboardTypes.contains(type) || type.hasPrefix("org.nspasteboard.") || legacyMarkerTypes.contains(type)
}

/// Internal write seam over `NSPasteboard` so unit tests can verify `.currentHostOnly` options.
@MainActor
protocol PasteboardWriteSink: AnyObject {
    var changeCount: Int { get }
    @discardableResult
    func prepareForNewContents(with options: NSPasteboard.ContentsOptions) -> Int
    @discardableResult
    func clearContents() -> Int
    @discardableResult
    func writeObjects(_ objects: [any NSPasteboardWriting]) -> Bool
    @discardableResult
    func setString(_ string: String, forType dataType: NSPasteboard.PasteboardType) -> Bool
}

extension NSPasteboard: PasteboardWriteSink {}

/// The general pasteboard.
@MainActor
public final class SystemPasteboard: PasteboardAccess {
    let general: NSPasteboard
    private let sink: any PasteboardWriteSink

    public init(pasteboard: NSPasteboard = .general) {
        self.general = pasteboard
        self.sink = pasteboard
    }

    init(pasteboard: NSPasteboard = .general, sink: any PasteboardWriteSink) {
        self.general = pasteboard
        self.sink = sink
    }

    public var accessBehavior: Int { general.accessBehavior.rawValue }

    public var changeCount: Int { sink.changeCount }

    var pasteboardItems: [NSPasteboardItem]? { general.pasteboardItems }

    public func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? {
        var total = 0
        var out: [SavedItem] = []
        for item in general.pasteboardItems ?? [] {
            var entries: [(type: String, data: Data)] = []
            for type in item.types where keep(type.rawValue) {
                guard let data = item.data(forType: type) else { continue }
                total += data.count
                if total > limit { return nil }
                entries.append((type.rawValue, data))
            }
            out.append(SavedItem(entries: entries))
        }
        return out
    }

    public func write(_ text: String, markers: [String]) -> Int {
        // Keep temporary pastes on this Mac only so Universal Clipboard does not relay them.
        sink.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        for marker in markers {
            item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
        }
        sink.writeObjects([item])
        // "record the value of changeCount at the time that you take ownership".
        return sink.changeCount
    }

    @discardableResult
    public func restore(_ items: [SavedItem]) -> Int {
        let isConcealed = items.contains { saved in
            saved.entries.contains { $0.0 == ClipMarkers.concealed }
        }
        if isConcealed {
            // Keep concealed restores on this Mac only so Universal Clipboard never relays secrets.
            sink.prepareForNewContents(with: .currentHostOnly)
        } else {
            sink.clearContents()
        }
        let restored = items.map { saved -> NSPasteboardItem in
            let item = NSPasteboardItem()
            for (type, data) in saved.entries {
                item.setData(data, forType: NSPasteboard.PasteboardType(type))
            }
            return item
        }
        sink.writeObjects(restored)
        return sink.changeCount
    }

    public func copy(_ text: String) {
        sink.clearContents()
        sink.setString(text, forType: .string)
    }

    public func copyMarked(_ text: String) {
        sink.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.own))
        sink.writeObjects([item])
    }

    public func copyConcealed(_ text: String) -> Int {
        sink.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.concealed))
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.own))
        sink.writeObjects([item])
        return sink.changeCount
    }

    @discardableResult
    public func clearContents() -> Int {
        sink.clearContents()
        return sink.changeCount
    }

    public func copyFile(_ path: String) {
        sink.clearContents()
        sink.writeObjects([URL(filePath: path) as NSURL])
    }

    public func copyImageData(_ data: Data, typeIdentifier: String) {
        let item = NSPasteboardItem()
        item.setData(data, forType: NSPasteboard.PasteboardType(typeIdentifier))
        sink.clearContents()
        sink.writeObjects([item])
    }

    public func writeImageData(_ data: Data, typeIdentifier: String, markers: [String]) -> Int {
        let item = NSPasteboardItem()
        item.setData(data, forType: NSPasteboard.PasteboardType(typeIdentifier))
        for marker in markers {
            item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
        }
        if markers.isEmpty {
            sink.clearContents()
        } else {
            sink.prepareForNewContents(with: .currentHostOnly)
        }
        sink.writeObjects([item])
        return sink.changeCount
    }

    public func writeClip(_ clip: ClipPayload) -> Int? {
        guard
            let objects = clipObjects(clip, read: { try? Data(contentsOf: URL(filePath: $0), options: .mappedIfSafe) })
        else { return nil }
        sink.clearContents()
        sink.writeObjects(objects)
        return sink.changeCount
    }

    public func writeClipUnrecorded(_ clip: ClipPayload) -> Int? {
        guard
            let objects = clipObjects(
                clip,
                markers: [ClipMarkers.transient, ClipMarkers.own],
                read: { try? Data(contentsOf: URL(filePath: $0), options: .mappedIfSafe) })
        else { return nil }
        sink.prepareForNewContents(with: .currentHostOnly)
        sink.writeObjects(objects)
        return sink.changeCount
    }

    public func writeClipAs(_ clip: ClipPayload, format: String) -> Int? {
        guard
            let objects = clipObjectsAs(
                clip, format: format,
                markers: [ClipMarkers.transient, ClipMarkers.own],
                read: { try? Data(contentsOf: URL(filePath: $0), options: .mappedIfSafe) })
        else { return nil }
        sink.prepareForNewContents(with: .currentHostOnly)
        sink.writeObjects(objects)
        return sink.changeCount
    }

    public func hasAnyItemWithTypes() -> Bool {
        guard let items = general.pasteboardItems, !items.isEmpty else { return false }
        return items.contains { !$0.types.isEmpty }
    }

    public func readPlainTextAndTypes() -> (text: String?, types: [String]) {
        let items = general.pasteboardItems ?? []
        let types = items.flatMap { $0.types.map(\.rawValue) }
        return (general.string(forType: .string), types)
    }
}

/// Side files bigger than this are not read back into a paste: the core stores none larger.
let maxSideFileBytes = CoreLimits.clipMaxRichBytes

/// The pasteboard objects for every format of `clip`; nil when the file it depends on is gone. Text
/// is one item with its rich formats beside it; files are one URL each, since the old filenames type
/// is deprecated for "multiple pasteboard items with NSPasteboardTypeFileURL".
@MainActor
func clipObjects(
    _ clip: ClipPayload, markers: [String] = [], read: (String) -> Data?
) -> [any NSPasteboardWriting]? {
    switch clip.kind {
    case .text:
        let item = NSPasteboardItem()
        item.setString(clip.text, forType: .string)
        // A missing side file is skipped: the text alone still pastes.
        if let path = clip.htmlPath, let data = read(path), data.count <= maxSideFileBytes {
            item.setData(data, forType: .html)
        }
        if let path = clip.rtfPath, let data = read(path), data.count <= maxSideFileBytes {
            item.setData(data, forType: .rtf)
        }
        for marker in markers {
            item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
        }
        return [item]
    case .image:
        guard let path = clip.imagePath, let data = read(path) else { return nil }
        let item = NSPasteboardItem()
        item.setData(data, forType: .png)
        for marker in markers {
            item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
        }
        return [item]
    case .files:
        let urls = withMaterializationOff {
            clip.filePaths.filter { FileManager.default.fileExists(atPath: $0) }.map {
                URL(filePath: $0)
            }
        }
        guard !urls.isEmpty else { return nil }
        if markers.isEmpty {
            return urls.map { $0 as NSURL }
        }
        return urls.enumerated().map { idx, url in
            let item = NSPasteboardItem()
            item.setString(url.absoluteString, forType: .fileURL)
            if idx == 0 {
                for marker in markers {
                    item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
                }
            }
            return item
        }
    }
}

/// Pasteboard objects for a single chosen format from `Paste As`.
@MainActor
func clipObjectsAs(
    _ clip: ClipPayload, format: String, markers: [String] = [], read: (String) -> Data?
) -> [any NSPasteboardWriting]? {
    let item = NSPasteboardItem()
    switch format {
    case "rtf":
        guard let path = clip.rtfPath, let data = read(path), data.count <= maxSideFileBytes else { return nil }
        item.setData(data, forType: .rtf)
        item.setString(clip.text, forType: .string)
    case "html":
        guard let path = clip.htmlPath, let data = read(path), data.count <= maxSideFileBytes else { return nil }
        item.setData(data, forType: .html)
        item.setString(clip.text, forType: .string)
    case "html_source":
        guard let path = clip.htmlPath, let data = read(path), data.count <= maxSideFileBytes,
            let source = String(data: data, encoding: .utf8)
        else { return nil }
        item.setString(source, forType: .string)
    case "paths":
        let text = clip.filePaths.joined(separator: "\n")
        guard !text.isEmpty else { return nil }
        item.setString(text, forType: .string)
    default:
        item.setString(clip.text, forType: .string)
    }
    for marker in markers {
        item.setData(Data(), forType: NSPasteboard.PasteboardType(marker))
    }
    return [item]
}
