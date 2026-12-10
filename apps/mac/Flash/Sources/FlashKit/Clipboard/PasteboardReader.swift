import AppKit
import FlashCore

/// The general pasteboard as the clipboard watcher reads it; a fake in the tests that fails the test
/// when content is read that should not be. Main thread only: AppKit documents no thread rule for
/// the pasteboard, so every read stays where AppKit itself reads it.
@MainActor
public protocol ClipboardSource: AnyObject {
    var changeCount: Int { get }
    /// `NSPasteboard.AccessBehavior` as its raw number; reading it reads no content.
    var accessBehavior: Int { get }
    /// The types of every item, in order; no content.
    func itemTypes() -> [[String]]
    /// The string of the first item that has `type`.
    func string(forType type: String) -> String?
    func data(forType type: String) -> Data?
    /// The file URLs on the pasteboard, as paths.
    func filePaths() -> [String]?
}

/// One copy the reader accepted, ready for the capture queue.
public struct ClipCandidate: Sendable, Equatable {
    public enum Body: Sendable, Equatable {
        case text(String, html: Data?, rtf: Data?)
        case png(Data)
        /// Converted to PNG on the capture queue, never on main.
        case tiff(Data)
        case files([String])
    }

    public var body: Body
    public var sourceApp: String?
    /// When the moved count was seen and when the main-thread read ended (CLOCK_UPTIME_RAW).
    public var seenAt: UInt64
    public var readAt: UInt64
    /// Pasteboard `changeCount` observed when this copy was read.
    public var changeCount: Int = 0

    public var kindName: String {
        switch body {
        case .text: return "text"
        case .png, .tiff: return "image"
        case .files: return "files"
        }
    }

    public var bytes: Int {
        switch body {
        case .text(let text, let html, let rtf): return text.utf8.count + (html?.count ?? 0) + (rtf?.count ?? 0)
        case .png(let data), .tiff(let data): return data.count
        case .files(let paths): return paths.reduce(0) { $0 + $1.utf8.count }
        }
    }
}

/// What reading one moved count gave.
public enum ClipRead: Sendable, Equatable {
    case capture(ClipCandidate)
    case skip(ClipSkip)
}

/// Reads one copy in the order that keeps secrets unread: the types of every item, then the
/// markers, then where the copy came from and the ignored apps, and only then any content.
public enum PasteboardReader {
    /// The bridge refuses more paths than this.
    public static let maxPaths = CoreLimits.clipMaxPaths
    /// The core drops longer text anyway, so neither it nor its rich formats are read past it.
    public static let maxTextBytes = CoreLimits.clipMaxTextBytes
    /// Applied to the PNG, after any conversion: a TIFF can be far larger than its PNG.
    public static let maxImageBytes = CoreLimits.clipMaxPngBytes

    /// Context for one clipboard read: ignored apps, frontmost app, apps activated since the last
    /// tick, and when the change was seen (CLOCK_UPTIME_RAW nanoseconds).
    public struct ReadContext: Sendable {
        public var ignored: Set<String>
        public var frontmost: String?
        public var activated: [String]
        public var seenAtNs: UInt64

        public init(ignored: Set<String>, frontmost: String?, activated: [String], seenAtNs: UInt64) {
            self.ignored = ignored
            self.frontmost = frontmost
            self.activated = activated
            self.seenAtNs = seenAtNs
        }
    }

    @MainActor
    public static func read(
        _ source: ClipboardSource, context: ReadContext, clock: () -> UInt64 = uptimeNanoseconds
    ) -> ClipRead {
        let items = source.itemTypes()
        if let reason = ClipMarkers.skipReason(items) {
            return .skip(reason)
        }
        let all = Set(items.flatMap { $0 })
        // The marker names the writer exactly; the front app is the next best guess.
        let marked = all.contains(ClipMarkers.source) ? source.string(forType: ClipMarkers.source) : nil
        let sourceApp = marked ?? context.frontmost
        // A copy in an ignored app followed by a quick switch is still skipped: any app that was in
        // front since the last tick counts, at the cost of an occasional skipped copy.
        let candidates = [marked, context.frontmost].compactMap { $0 } + context.activated
        if candidates.contains(where: { context.ignored.contains($0.lowercased()) }) {
            return .skip(.ignored)
        }
        let body: ClipCandidate.Body
        if all.contains(NSPasteboard.PasteboardType.fileURL.rawValue) {
            guard let paths = source.filePaths() else { return .skip(.timeout) }
            let kept = paths.filter { !$0.contains("\n") }.prefix(maxPaths)
            guard !kept.isEmpty else { return .skip(.unknown) }
            body = .files(Array(kept))
        } else if items.first?.contains(NSPasteboard.PasteboardType.string.rawValue) == true {
            guard let text = source.string(forType: NSPasteboard.PasteboardType.string.rawValue) else {
                return .skip(.timeout)
            }
            guard text.utf8.count <= maxTextBytes else { return .skip(.tooBig) }
            let html =
                all.contains(NSPasteboard.PasteboardType.html.rawValue)
                ? source.data(forType: NSPasteboard.PasteboardType.html.rawValue) : nil
            let rtf =
                all.contains(NSPasteboard.PasteboardType.rtf.rawValue)
                ? source.data(forType: NSPasteboard.PasteboardType.rtf.rawValue) : nil
            body = .text(text, html: html, rtf: rtf)
        } else if all.contains(NSPasteboard.PasteboardType.png.rawValue) {
            guard let png = source.data(forType: NSPasteboard.PasteboardType.png.rawValue) else {
                return .skip(.timeout)
            }
            guard png.count <= maxImageBytes else { return .skip(.tooBig) }
            body = .png(png)
        } else if all.contains(NSPasteboard.PasteboardType.tiff.rawValue) {
            guard let tiff = source.data(forType: NSPasteboard.PasteboardType.tiff.rawValue) else {
                return .skip(.timeout)
            }
            body = .tiff(tiff)
        } else {
            return .skip(.unknown)
        }
        return .capture(ClipCandidate(body: body, sourceApp: sourceApp, seenAt: context.seenAtNs, readAt: clock()))
    }
}

extension SystemPasteboard: ClipboardSource {
    public func itemTypes() -> [[String]] {
        (pasteboardItems ?? []).map { $0.types.map(\.rawValue) }
    }

    public func string(forType type: String) -> String? {
        general.string(forType: NSPasteboard.PasteboardType(type))
    }

    public func data(forType type: String) -> Data? {
        general.data(forType: NSPasteboard.PasteboardType(type))
    }

    public func filePaths() -> [String]? {
        let urls = general.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        return urls?.map { $0.path(percentEncoded: false) }
    }
}
