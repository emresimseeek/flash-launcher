import AppKit
import FlashCore
import UniformTypeIdentifiers

/// The two drawn appearances. macOS 26's tinted and clear icon styles have no public drawing API
/// in the headers read, so they are not keyed (a known gap).
public enum IconAppearance: String, CaseIterable, Sendable {
    case aqua
    case darkAqua

    var name: NSAppearance.Name {
        switch self {
        case .aqua: return .aqua
        case .darkAqua: return .darkAqua
        }
    }

    /// The variant for a view's effective appearance.
    @MainActor
    public init(matching appearance: NSAppearance) {
        self = appearance.isDark ? .darkAqua : .aqua
    }
}

/// A bundle id as a file-name part: lowercased (ids are case-insensitive, and so is the default
/// APFS volume), `[a-z0-9-]` and inner dots kept, every other byte `%XX`. No name can leave the
/// folder or be empty.
public func escapedIconID(_ id: String) -> String {
    var out = ""
    let bytes = Array(id.lowercased().utf8)
    for (index, byte) in bytes.enumerated() {
        let isLower = byte >= UInt8(ascii: "a") && byte <= UInt8(ascii: "z")
        let isDigit = byte >= UInt8(ascii: "0") && byte <= UInt8(ascii: "9")
        let innerDot = byte == UInt8(ascii: ".") && index > 0
        if isLower || isDigit || byte == UInt8(ascii: "-") || innerDot {
            out.append(Character(UnicodeScalar(byte)))
        } else {
            out += String(format: "%%%02X", byte)
        }
    }
    return out.isEmpty ? "%00" : out
}

/// Bumped whenever the drawing or bundle freshness rules change, so files drawn by an older build
/// never match a lookup: they are drawn again and the old ones dropped like any older app version.
/// 2: the drawing filled only the lower-left quarter of the bitmap before.
/// 3: drop icons that could have been cached while an app bundle was still mid-copy.
let iconFileFormat = 3

/// `<escapedID>@<modifiedMs>@<appearance>@v<format>.png`; the id stays first, as the folder
/// listing splits a name at its first `@`.
public func iconFileName(id: String, modifiedMs: Int64, appearance: IconAppearance) -> String {
    "\(escapedIconID(id))@\(modifiedMs)@\(appearance.rawValue)@v\(iconFileFormat).png"
}

/// Draws one app icon as PNG data. Injected, so tests count the drawing.
public protocol IconDrawer: Sendable {
    func pngData(forFile path: String, appearance: IconAppearance) -> Data?
}

/// Rasterizes `image` into a bitmap rep at the icon raster token size (`PanelMetrics.iconRasterPixels`
/// pixels, `PanelMetrics.iconRasterPoints` points). When `appearance` is non-nil, draws under it.
func rasterizeIconRep(_ image: NSImage, appearance: NSAppearance?) -> NSBitmapImageRep? {
    guard
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: PanelMetrics.iconRasterPixels,
            pixelsHigh: PanelMetrics.iconRasterPixels, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
    else { return nil }
    // The context takes its scale from the rep's point size when it is made: sized afterwards,
    // the point-sized draw filled only the lower-left quarter of the pixel bitmap.
    let points = PanelMetrics.iconRasterPoints
    rep.size = NSSize(width: points, height: points)
    guard let context = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    let drawImage = { image.draw(in: NSRect(origin: .zero, size: rep.size)) }
    if let appearance {
        appearance.performAsCurrentDrawingAppearance(drawImage)
    } else {
        drawImage()
    }
    context.flushGraphics()
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

/// Rasterizes `image` into an `NSImage` backed by one bitmap rep at the icon raster token size.
func rasterizeIcon(_ image: NSImage, appearance: NSAppearance?) -> NSImage? {
    guard let rep = rasterizeIconRep(image, appearance: appearance) else { return nil }
    let out = NSImage(size: rep.size)
    out.addRepresentation(rep)
    return out
}

/// Draws `NSWorkspace.icon(forFile:)` at the raster token's pixels (half as many points, @2x).
/// Changing the token changes every file's pixels, which `iconFileFormat` must then name. Runs off
/// the main thread: the
/// workspace call is documented as safe "from any thread", and a secondary thread gets its own
/// `NSGraphicsContext`, whose drawing it must flush itself (Threading Programming Guide).
public struct WorkspaceIconDrawer: IconDrawer {
    public init() {}

    public func pngData(forFile path: String, appearance: IconAppearance) -> Data? {
        guard let drawing = NSAppearance(named: appearance.name),
            let rep = rasterizeIconRep(NSWorkspace.shared.icon(forFile: path), appearance: drawing)
        else { return nil }
        return rep.representation(using: .png, properties: [:])
    }
}

/// App icons, cached by the app and never sent to the core. Files live in
/// `~/Library/Caches/flash/icons/`; rows read them through a main-actor index, so a row never
/// touches the disk to learn a file name.
@MainActor
public final class IconCache: RowDecorations {
    private let folder: URL
    private let drawer: IconDrawer
    private let queue = DispatchQueue(label: "flash.icons", qos: .utility)
    /// The files on disk per escaped id; listed once at start, then kept in step.
    private var files: [String: Set<String>] = [:]
    /// The chosen app per icon key, as the catalog last posted it.
    private var entries: [String: IconEntry] = [:]
    /// Installed plugins' icon paths, keyed by plugin id.
    private var pluginIconPaths: [String: String] = [:]
    private let memory = NSCache<NSString, NSImage>()
    // The URL path ends in "/"; the parent folders compared against it never do.
    private let home = normalizedPath(FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false))

    public init(folder: URL, drawer: IconDrawer = WorkspaceIconDrawer()) {
        self.folder = folder
        self.drawer = drawer
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false))) ?? [] {
            guard let id = name.split(separator: "@", maxSplits: 1).first else { continue }
            files[String(id), default: []].insert(name)
        }
    }

    /// The file names on disk for `id` (tests).
    public func fileNames(forID id: String) -> Set<String> {
        files[escapedIconID(id)] ?? []
    }

    /// The catalog's chosen apps changed: remember all of them, and write the missing icons of the
    /// changed ones. Returns when the writes and the clean-up of older versions are done.
    public func update(all: [IconEntry], changed: [IconEntry]) async {
        entries = Dictionary(all.map { ($0.iconKey, $0) }, uniquingKeysWith: { _, last in last })
        var work: [(entry: IconEntry, missing: [IconAppearance])] = []
        for entry in changed {
            let have = files[escapedIconID(entry.iconKey)] ?? []
            let missing = IconAppearance.allCases.filter {
                !have.contains(iconFileName(id: entry.iconKey, modifiedMs: entry.modifiedMs, appearance: $0))
            }
            work.append((entry, missing))
        }
        let written = await draw(work)
        for (entry, names) in written {
            keepOnly(names, forID: entry.iconKey)
        }
    }

    private func draw(_ work: [(entry: IconEntry, missing: [IconAppearance])]) async -> [(IconEntry, Set<String>)] {
        let folder = folder
        let drawer = drawer
        return await withCheckedContinuation { continuation in
            queue.async {
                let out = work.map { (entry, missing) in
                    (entry, Self.drawMissing(entry: entry, missing: missing, folder: folder, drawer: drawer))
                }
                continuation.resume(returning: out)
            }
        }
    }

    private nonisolated static func drawMissing(
        entry: IconEntry, missing: [IconAppearance], folder: URL, drawer: IconDrawer
    ) -> Set<String> {
        var names: Set<String> = []
        for appearance in IconAppearance.allCases {
            let name = iconFileName(id: entry.iconKey, modifiedMs: entry.modifiedMs, appearance: appearance)
            if missing.contains(appearance) {
                guard let data = drawer.pngData(forFile: entry.launch, appearance: appearance),
                    (try? data.write(to: folder.appending(path: name), options: .atomic)) != nil
                else { continue }
            }
            names.insert(name)
        }
        return names
    }

    /// Deletes the other versions of one id by exact name; never a glob, so an id that shares a
    /// prefix keeps its files.
    private func keepOnly(_ names: Set<String>, forID id: String) {
        let key = escapedIconID(id)
        for old in (files[key] ?? []).subtracting(names) {
            try? FileManager.default.removeItem(at: folder.appending(path: old))
        }
        files[key] = names
    }

    /// Updates the plugin icon paths from the core's installed list.
    public func updatePlugins(_ plugins: [InstalledPlugin]) {
        var next: [String: String] = [:]
        next.reserveCapacity(plugins.count)
        for plugin in plugins where !plugin.id.isEmpty && !plugin.iconPath.isEmpty {
            next[plugin.id] = plugin.iconPath
        }
        pluginIconPaths = next
    }

    /// Loads and rasterizes a plugin icon PNG once into the memory cache at the token raster size;
    /// returns nil when the plugin has no icon or the file cannot be read, so the row falls back
    /// to its symbol.
    private func pluginIcon(forID id: String) -> NSImage? {
        guard let path = pluginIconPaths[id], !path.isEmpty else { return nil }
        let key = "plugin:\(id)@\(path)" as NSString
        if let cached = memory.object(forKey: key) {
            return cached
        }
        guard let raw = NSImage(contentsOfFile: path),
            let rasterized = rasterizeIcon(raw, appearance: nil)
        else { return nil }
        memory.setObject(rasterized, forKey: key)
        return rasterized
    }

    // MARK: RowDecorations

    /// Image clips' thumbnails; nil leaves image clips with the generic icon.
    public var thumbnails: ClipThumbnails?
    /// Type icons for file and folder rows.
    public var fileIcons = FileIcons()
    /// Website icons for Quicklink rows; nil or provider off keeps the generic icon.
    public var favicons: FaviconCache?

    public func icon(for row: ResultRow, appearance: NSAppearance) -> NSImage? {
        if row.kind == ResultRow.pluginKind || row.kind == ResultRow.pluginItemKind {
            return pluginIcon(forID: row.iconKey)
        }
        if row.kind == ResultRow.quicklinkKind, let favicon = favicons?.image(forURLTemplate: row.subtitle) {
            return favicon
        }
        if row.isFileOrFolder {
            return fileIcons.icon(name: row.title, isFolder: row.kind == ResultRow.dirKind, appearance: appearance)
        }
        if row.kind == ResultRow.projectKind {
            let name = (row.iconKey as NSString).lastPathComponent
            let ext = (name as NSString).pathExtension
            return fileIcons.icon(name: name, isFolder: ext.isEmpty, appearance: appearance)
        }
        if row.kind == ResultRow.noteKind {
            let name = (row.iconKey as NSString).lastPathComponent
            return fileIcons.icon(name: name, isFolder: false, appearance: appearance)
        }
        if row.kind == ResultRow.clipKind {
            if ClipThumbnails.isImageKey(row.iconKey) {
                return thumbnails?.image(forKey: row.iconKey, pixels: PanelMetrics.thumbnailPixels)
                    ?? NSWorkspace.shared.icon(for: .image)
            }
            if entries[row.iconKey] == nil {
                // The source app is unknown or the key is empty: a plain document.
                return NSWorkspace.shared.icon(for: .plainText)
            }
        }
        if row.kind == ResultRow.screenshotKind {
            return thumbnails?.screenshotImage(forPath: row.iconKey, pixels: PanelMetrics.thumbnailPixels)
                ?? NSWorkspace.shared.icon(for: .image)
        }
        guard let entry = entries[row.iconKey] else { return nil }
        let name = iconFileName(
            id: entry.iconKey, modifiedMs: entry.modifiedMs, appearance: IconAppearance(matching: appearance))
        // The key holds the version and the appearance, so an update or a switch misses.
        if let cached = memory.object(forKey: name as NSString) {
            return cached
        }
        if files[escapedIconID(entry.iconKey)]?.contains(name) == true,
            let image = NSImage(contentsOf: folder.appending(path: name))
        {
            memory.setObject(image, forKey: name as NSString)
            return image
        }
        // Not written yet: this row only, not cached.
        return NSWorkspace.shared.icon(forFile: entry.launch)
    }

    /// An app's title for the settings window: its bundle's file name, the name the Finder shows.
    public func appTitle(forIconKey key: String) -> String? {
        guard let launch = entries[key]?.launch else { return nil }
        return ((launch as NSString).lastPathComponent as NSString).deletingPathExtension
    }

    public func folder(for row: ResultRow) -> String {
        guard row.kind == ResultRow.appKind, let entry = entries[row.iconKey] else { return "" }
        return shortenedHome((entry.launch as NSString).deletingLastPathComponent, home: home)
    }
}
