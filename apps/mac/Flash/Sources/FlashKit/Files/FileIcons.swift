import AppKit
import UniformTypeIdentifiers

/// The icon source for file rows, so the logic tests can see it is never asked for an item.
@MainActor
public protocol TypeIconSource: AnyObject {
    /// The icon of a content type; never reads a file.
    func icon(for type: UTType) -> NSImage
}

/// `NSWorkspace.icon(for:)` by content type.
@MainActor
public final class WorkspaceTypeIcons: TypeIconSource {
    public init() {}

    public func icon(for type: UTType) -> NSImage {
        NSWorkspace.shared.icon(for: type)
    }
}

/// Icons of file and folder rows by type, never by file: `icon(forFile:)` reads the item, which on
/// the main thread could stall the panel on a slow or sleeping disk. Custom per-file icons and the
/// icons of app bundles are not shown; the type's icon stands for them.
@MainActor
public final class FileIcons {
    /// At most this many type icons stay in memory; a list of files uses only a handful.
    public static let capacity = 256
    private let source: TypeIconSource
    private var cache: [String: NSImage] = [:]
    private var order: [String] = []

    public init(source: TypeIconSource = WorkspaceTypeIcons()) {
        self.source = source
    }

    public var cachedCount: Int { cache.count }

    /// The icon for a row named `name`; `isFolder` for folder rows.
    public func icon(name: String, isFolder: Bool, appearance: NSAppearance) -> NSImage {
        let type: UTType
        if isFolder {
            type = .folder
        } else if let dot = name.lastIndex(of: "."), dot != name.startIndex,
            let byExtension = Self.type(forExtension: String(name[name.index(after: dot)...]))
        {
            type = byExtension
        } else {
            type = .data
        }
        let look = appearance.matchedAquaName
        let key = type.identifier + "|" + (look?.rawValue ?? "")
        if let cached = cache[key] { return cached }
        let image = Self.rasterized(source.icon(for: type), appearance: look.flatMap(NSAppearance.init) ?? appearance)
        if cache.count >= Self.capacity, let oldest = order.first {
            order.removeFirst()
            cache[oldest] = nil
        }
        cache[key] = image
        order.append(key)
        return image
    }

    /// The declared type of `ext`. The plain lookup assumes a file (`conformingTo: .data`), so a
    /// package extension such as `rtfd` or `bundle` gets a dynamic type and the generic icon; a
    /// second lookup as a package finds the declared one. An extension that is neither keeps the
    /// first answer, so an unknown file never shows a package icon.
    static func type(forExtension ext: String) -> UTType? {
        guard let plain = UTType(filenameExtension: ext) else { return nil }
        guard plain.isDynamic, let package = UTType(filenameExtension: ext, conformingTo: .package),
            !package.isDynamic
        else { return plain }
        return package
    }

    /// The declared package type of `ext` for an item known to be a directory, or nil for a plain
    /// folder. The plain lookup above is not enough here: `app` alone resolves to the declared file
    /// type `com.apple.application-file`, which does not conform to `.package`, while asked as a
    /// package it is `com.apple.application-bundle`. A dotted folder name such as `node.js` or
    /// `v1.2` only gets a dynamic type that way, so it stays a folder.
    static func packageType(forExtension ext: String) -> UTType? {
        guard let package = UTType(filenameExtension: ext, conformingTo: .package), !package.isDynamic,
            package.conforms(to: .package)
        else { return nil }
        return package
    }

    /// The workspace's type icon holds representations up to 2048 px that draw on demand. Given to
    /// the rows' image views as it is, it cost a helper 20 MB of Core Animation memory over 20 root
    /// queries with file rows (footprint 74 MB against 39 MB without files; 160 KB and 42 MB with
    /// this bitmap). One bitmap at the icon cache's size, as app icons are kept, draws the same at
    /// the row's 22 pt.
    static func rasterized(_ image: NSImage, appearance: NSAppearance) -> NSImage {
        rasterizeIcon(image, appearance: appearance) ?? image
    }
}
